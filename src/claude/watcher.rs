use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use notify::{RecursiveMode, Watcher};
use tokio::sync::mpsc;

use crate::claude::transcript::{Entry, TranscriptReader, identify};
use crate::core::names::{Names, clean, project_name};
use crate::core::time::{local_date_of_ms, local_midnight_ms, now_ms, system_time_ms};
use crate::daemon::Shared;

const RESCAN_INTERVAL: Duration = Duration::from_secs(30);

pub fn projects_dir(claude_dir: &Path) -> PathBuf {
    claude_dir.join("projects")
}

pub async fn run(shared: Arc<Shared>, mut hinted: mpsc::UnboundedReceiver<PathBuf>) {
    let projects = projects_dir(&shared.claude_dir);
    let (tx, mut changed) = mpsc::unbounded_channel::<PathBuf>();
    let mut watcher: Option<notify::RecommendedWatcher> = None;
    let mut reader = TranscriptReader::default();
    let mut mtimes: HashMap<PathBuf, u64> = HashMap::new();
    let mut rescan = tokio::time::interval(RESCAN_INTERVAL);
    let mut shutdown = shared.shutdown_signal();

    loop {
        tokio::select! {
            _ = rescan.tick() => {
                if watcher.is_none() && projects.is_dir() {
                    watcher = start_watcher(&projects, tx.clone());
                }
                let since = scan_threshold(&shared);
                let scan_dir = projects.clone();
                let files = tokio::task::spawn_blocking(move || list_recent(&scan_dir, since))
                    .await
                    .unwrap_or_default();
                for (path, mtime) in files {
                    if mtimes.get(&path) != Some(&mtime) {
                        process(&shared, &mut reader, &mut mtimes, &projects, &path);
                    }
                }
                mtimes.retain(|_, m| *m >= since);
            }
            Some(path) = changed.recv() => {
                process(&shared, &mut reader, &mut mtimes, &projects, &path);
            }
            Some(path) = hinted.recv() => {
                process(&shared, &mut reader, &mut mtimes, &projects, &path);
            }
            _ = shutdown.changed() => break,
        }
    }
}

fn scan_threshold(shared: &Shared) -> u64 {
    let now = now_ms();
    let midnight = local_midnight_ms(local_date_of_ms(now));
    let remove_after = shared.config().states.remove_after_secs * 1000;
    midnight.min(now.saturating_sub(remove_after))
}

fn start_watcher(projects: &Path, tx: mpsc::UnboundedSender<PathBuf>) -> Option<notify::RecommendedWatcher> {
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res
            && (event.kind.is_modify() || event.kind.is_create())
        {
            for path in event.paths {
                if path.extension().is_some_and(|e| e == "jsonl") {
                    let _ = tx.send(path);
                }
            }
        }
    })
    .ok()?;
    match watcher.watch(projects, RecursiveMode::Recursive) {
        Ok(()) => Some(watcher),
        Err(e) => {
            tracing::warn!("cannot watch transcripts, falling back to periodic scans: {e}");
            None
        }
    }
}

pub fn list_recent(projects: &Path, since_ms: u64) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    let Ok(slugs) = std::fs::read_dir(projects) else {
        return out;
    };
    for slug in slugs.flatten() {
        let Ok(entries) = std::fs::read_dir(slug.path()) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_file() {
                push_if_recent(&mut out, path, &meta, since_ms);
            } else if meta.is_dir() && dir_mtime(&meta) >= since_ms {
                let Ok(subagents) = std::fs::read_dir(path.join("subagents")) else {
                    continue;
                };
                for sub in subagents.flatten() {
                    if let Ok(meta) = sub.metadata() {
                        push_if_recent(&mut out, sub.path(), &meta, since_ms);
                    }
                }
            }
        }
    }
    out
}

fn dir_mtime(meta: &std::fs::Metadata) -> u64 {
    meta.modified().map(system_time_ms).unwrap_or(u64::MAX)
}

fn push_if_recent(out: &mut Vec<(PathBuf, u64)>, path: PathBuf, meta: &std::fs::Metadata, since: u64) {
    if path.extension().is_some_and(|e| e == "jsonl") {
        let mtime = meta.modified().map(system_time_ms).unwrap_or(0);
        if mtime >= since {
            out.push((path, mtime));
        }
    }
}

fn process(
    shared: &Shared,
    reader: &mut TranscriptReader,
    mtimes: &mut HashMap<PathBuf, u64>,
    projects: &Path,
    path: &Path,
) {
    let Some(id) = identify(projects, path) else {
        return;
    };
    let mtime = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map(system_time_ms)
        .unwrap_or_else(|_| system_time_ms(SystemTime::now()));
    mtimes.insert(path.to_path_buf(), mtime);
    let entries = match reader.read_new(path) {
        Ok(entries) => entries,
        Err(_) => {
            reader.forget(path);
            return;
        }
    };
    let now = now_ms();
    let config = shared.config();
    let recent = now.saturating_sub(mtime) < config.states.remove_after_secs * 1000;
    let mut model = None;
    let mut interrupt = None;
    let mut names = Names::default();
    let home = crate::core::paths::home_dir();
    {
        let mut store = shared.store();
        for entry in &entries {
            match entry {
                Entry::Assistant {
                    key,
                    ts,
                    model: m,
                    usage,
                    cwd,
                    branch,
                } => {
                    if let Some(usage) = usage {
                        store.record_usage(now, *ts, key, *usage);
                    }
                    if !id.subagent && m.is_some() {
                        model = m.clone();
                    }
                    if !id.subagent {
                        if let Some(cwd) = cwd {
                            names.project = project_name(cwd, home.as_deref()).or(names.project);
                        }
                        if let Some(branch) = branch {
                            names.branch = clean(branch).or(names.branch);
                        }
                    }
                }
                Entry::Title { custom, text } if !id.subagent => {
                    let target = if *custom {
                        &mut names.title
                    } else {
                        &mut names.ai_title
                    };
                    *target = clean(text).or(target.take());
                }
                Entry::Title { .. } => {}
                Entry::Interrupt { ts } if !id.subagent => interrupt = Some(*ts),
                Entry::Interrupt { .. } => {}
            }
        }
        if recent && (!entries.is_empty() || store.has_session(&id.session_id)) {
            store.apply_transcript_activity(&id.session_id, mtime, model.as_deref(), interrupt);
        }
        if !names.is_empty() {
            store.apply_transcript_names(&id.session_id, &names);
        }
    }
    shared.mark_dirty();
}
