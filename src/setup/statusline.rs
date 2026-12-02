use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::settings::{SettingsFile, managed_settings_files, project_settings_files};
use crate::core::fsutil;
use crate::core::paths::Paths;

pub const DEPTH_ENV: &str = "DISCLAUDE_STATUSLINE_DEPTH";
const PREVIOUS_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_OUTPUT: u64 = 64 * 1024;
const MAX_BACKUPS: usize = 3;
const BACKUP_MARK: &str = ".disclaude-backup-";

#[derive(Debug, Serialize, Deserialize)]
pub struct Previous {
    pub version: u32,
    pub status_line: Option<Value>,
    #[serde(default)]
    pub created_file: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InstallOutcome {
    Installed { backup: Option<PathBuf> },
    Repaired,
    AlreadyInstalled,
}

#[derive(Debug, PartialEq, Eq)]
pub enum UninstallOutcome {
    Restored,
    NotInstalled,
    ChangedSinceSetup,
}

pub fn settings_path(claude_dir: &Path) -> PathBuf {
    claude_dir.join("settings.json")
}

pub fn command_for(exe: &Path) -> String {
    format!("{} statusline", shell_quote(&exe.display().to_string()))
}

fn shell_quote(path: &str) -> String {
    if cfg!(windows) {
        return format!("\"{path}\"");
    }
    let safe = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+@:,".contains(c));
    if safe {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

pub fn split_command(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut in_word = false;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') if matches!(chars.peek(), Some('"' | '\\' | '$' | '`')) => {
                current.extend(chars.next());
            }
            (Some(_), c) => current.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                in_word = true;
            }
            (None, c) if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut current));
                    in_word = false;
                }
            }
            (None, c) => {
                current.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(current);
    }
    words
}

fn is_disclaude_binary(word: &str) -> bool {
    let name = word
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(word)
        .to_ascii_lowercase();
    name == "disclaude" || name == "disclaude.exe"
}

pub fn is_disclaude_command(command: &str) -> bool {
    let words = split_command(command);
    words.iter().any(|word| {
        word.split(|c: char| c.is_whitespace() || ";|&()`'\"".contains(c))
            .any(is_disclaude_binary)
    })
}

pub fn ours(value: Option<&Value>) -> Option<&str> {
    let command = value?.get("command")?.as_str()?;
    let words = split_command(command);
    (words.first().is_some_and(|w| is_disclaude_binary(w)) && words.get(1).is_some_and(|w| w == "statusline"))
        .then_some(command)
}

pub fn binary_of(command: &str) -> Option<PathBuf> {
    split_command(command).into_iter().next().map(PathBuf::from)
}

pub fn read_previous(paths: &Paths) -> Option<Previous> {
    let text = std::fs::read_to_string(paths.statusline_previous_file()).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn install(paths: &Paths, claude_dir: &Path, exe: &Path) -> Result<InstallOutcome> {
    let mut settings = SettingsFile::read(&settings_path(claude_dir))?;
    let command = command_for(exe);
    if let Some(existing) = ours(settings.status_line()) {
        if existing == command || binary_of(existing).is_some_and(|b| b.exists()) {
            return Ok(InstallOutcome::AlreadyInstalled);
        }
        let mut value = settings.status_line().cloned().unwrap_or_else(|| json!({}));
        value["command"] = Value::String(command);
        settings.root.insert("statusLine".into(), value);
        settings.write()?;
        return Ok(InstallOutcome::Repaired);
    }

    let backup = if settings.exists {
        Some(backup(&settings.path)?)
    } else {
        None
    };
    fsutil::ensure_private_dir(&paths.state_dir)?;
    let previous = Previous {
        version: 1,
        status_line: settings.status_line().cloned(),
        created_file: !settings.exists,
    };
    fsutil::write_private_atomic(
        &paths.statusline_previous_file(),
        serde_json::to_string_pretty(&previous)?.as_bytes(),
    )?;
    settings.root.insert(
        "statusLine".into(),
        json!({ "type": "command", "command": command }),
    );
    if let Err(e) = settings.write() {
        let _ = std::fs::remove_file(paths.statusline_previous_file());
        return Err(e);
    }
    Ok(InstallOutcome::Installed { backup })
}

pub fn uninstall(paths: &Paths, claude_dir: &Path) -> Result<UninstallOutcome> {
    let Some(previous) = read_previous(paths) else {
        return Ok(UninstallOutcome::NotInstalled);
    };
    let mut settings = SettingsFile::read(&settings_path(claude_dir))?;
    let outcome = if ours(settings.status_line()).is_some() {
        match previous.status_line {
            Some(value) => {
                settings.root.insert("statusLine".into(), value);
            }
            None => {
                settings.root.shift_remove("statusLine");
            }
        }
        if previous.created_file && settings.root.is_empty() {
            std::fs::remove_file(&settings.path)
                .with_context(|| format!("cannot remove {}", settings.path.display()))?;
        } else {
            settings.write()?;
        }
        UninstallOutcome::Restored
    } else {
        UninstallOutcome::ChangedSinceSetup
    };
    std::fs::remove_file(paths.statusline_previous_file())
        .with_context(|| "cannot remove statusline-previous.json")?;
    Ok(outcome)
}

fn backup(path: &Path) -> Result<PathBuf> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%.3f");
    let name = format!(
        "{}{BACKUP_MARK}{stamp}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("settings.json")
    );
    let target = path.with_file_name(name);
    let bytes = std::fs::read(path)?;
    fsutil::write_private_atomic(&target, &bytes)?;
    prune_backups(path)?;
    Ok(target)
}

fn prune_backups(path: &Path) -> Result<()> {
    let Some(dir) = path.parent() else { return Ok(()) };
    let prefix = format!(
        "{}{BACKUP_MARK}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or_default()
    );
    let mut backups: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix))
        })
        .collect();
    backups.sort();
    while backups.len() > MAX_BACKUPS {
        let oldest = backups.remove(0);
        std::fs::remove_file(&oldest)?;
    }
    Ok(())
}

pub fn overriding_files(project_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = managed_settings_files();
    if let Some(dir) = project_dir {
        candidates.extend(project_settings_files(dir));
    }
    candidates
        .into_iter()
        .filter(|path| {
            SettingsFile::read(path)
                .ok()
                .is_some_and(|s| s.exists && s.status_line().is_some())
        })
        .collect()
}

pub fn run_previous(previous: &Previous, input: &[u8]) -> Option<Vec<u8>> {
    let value = previous.status_line.as_ref()?;
    let command = value.get("command")?.as_str()?;
    if command.trim().is_empty() || is_disclaude_command(command) {
        return None;
    }
    run_shell(command, input, PREVIOUS_TIMEOUT)
}

fn shell_command(command: &str) -> Command {
    #[cfg(windows)]
    {
        if let Some(bash) = git_bash() {
            let mut c = Command::new(bash);
            c.arg("-c").arg(command);
            return c;
        }
        let mut c = Command::new("cmd");
        c.arg("/C").arg(command);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("sh");
        c.arg("-c").arg(command);
        c
    }
}

#[cfg(windows)]
fn git_bash() -> Option<PathBuf> {
    if let Some(path) = crate::core::paths::env_path("CLAUDE_CODE_GIT_BASH_PATH").filter(|p| p.exists()) {
        return Some(path);
    }
    let from_git = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join("git.exe"))
            .find(|git| git.exists())
            .and_then(|git| {
                git.parent()?
                    .parent()
                    .map(|root| root.join("bin").join("bash.exe"))
            })
            .filter(|bash| bash.exists())
    });
    from_git.or_else(|| {
        ["ProgramFiles", "ProgramW6432", "LOCALAPPDATA"]
            .iter()
            .filter_map(std::env::var_os)
            .flat_map(|base| {
                let base = PathBuf::from(base);
                [
                    base.join("Git").join("bin").join("bash.exe"),
                    base.join("Programs").join("Git").join("bin").join("bash.exe"),
                ]
            })
            .find(|p| p.exists())
    })
}

pub fn run_shell(command: &str, input: &[u8], timeout: Duration) -> Option<Vec<u8>> {
    let mut child = shell_command(command)
        .env(DEPTH_ENV, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let input = input.to_vec();
    std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = (&mut stdout).take(MAX_OUTPUT).read_to_end(&mut out);
        let _ = tx.send(out);
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(dir: &Path) -> Paths {
        Paths {
            config_dir: dir.join("config"),
            state_dir: dir.join("state"),
        }
    }

    fn exe(dir: &Path) -> PathBuf {
        let exe = dir.join("bin dir").join("disclaude");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        exe
    }

    #[test]
    fn splits_shell_words() {
        assert_eq!(
            split_command(r#"'/a b/disclaude' statusline --x "y \"z\"""#),
            vec!["/a b/disclaude", "statusline", "--x", r#"y "z""#]
        );
        assert!(is_disclaude_command("bash -c 'disclaude statusline'"));
        assert!(!is_disclaude_command("ccstatusline"));
    }

    #[test]
    fn round_trip_restores_the_whole_previous_value() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        std::fs::create_dir_all(&claude).unwrap();
        let original = r#"{
  "model": "opus",
  "statusLine": {
    "type": "command",
    "command": "~/bin/line.sh | cut -c1-80",
    "padding": 2
  },
  "env": {
    "A": "1"
  }
}
"#;
        std::fs::write(settings_path(&claude), original).unwrap();
        let paths = paths(dir.path());
        let exe = exe(dir.path());

        let first = install(&paths, &claude, &exe).unwrap();
        assert!(matches!(first, InstallOutcome::Installed { backup: Some(_) }));
        assert_eq!(
            install(&paths, &claude, &exe).unwrap(),
            InstallOutcome::AlreadyInstalled
        );
        let installed = std::fs::read_to_string(settings_path(&claude)).unwrap();
        assert!(installed.contains("statusline"));
        let keys: Vec<String> = serde_json::from_str::<serde_json::Map<String, Value>>(&installed)
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(keys, ["model", "statusLine", "env"]);

        assert_eq!(uninstall(&paths, &claude).unwrap(), UninstallOutcome::Restored);
        assert_eq!(std::fs::read_to_string(settings_path(&claude)).unwrap(), original);
        assert_eq!(
            uninstall(&paths, &claude).unwrap(),
            UninstallOutcome::NotInstalled
        );
    }

    #[test]
    fn missing_settings_get_created_and_removed_again() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        let paths = paths(dir.path());
        let exe = exe(dir.path());
        assert_eq!(
            install(&paths, &claude, &exe).unwrap(),
            InstallOutcome::Installed { backup: None }
        );
        uninstall(&paths, &claude).unwrap();
        assert!(!settings_path(&claude).exists());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_settings_stay_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        let dotfiles = dir.path().join("dotfiles");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&dotfiles).unwrap();
        let original = "{\n  \"theme\": \"dark\"\n}\n";
        std::fs::write(dotfiles.join("settings.json"), original).unwrap();
        std::os::unix::fs::symlink(dotfiles.join("settings.json"), settings_path(&claude)).unwrap();
        let paths = paths(dir.path());

        install(&paths, &claude, &exe(dir.path())).unwrap();
        let link = std::fs::symlink_metadata(settings_path(&claude)).unwrap();
        assert!(link.file_type().is_symlink());
        assert!(
            std::fs::read_to_string(dotfiles.join("settings.json"))
                .unwrap()
                .contains("statusline")
        );
        uninstall(&paths, &claude).unwrap();
        assert!(
            std::fs::symlink_metadata(settings_path(&claude))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_to_string(dotfiles.join("settings.json")).unwrap(),
            original
        );
    }

    #[test]
    fn invalid_json_is_never_touched() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(settings_path(&claude), "{ broken").unwrap();
        assert!(install(&paths(dir.path()), &claude, &exe(dir.path())).is_err());
        assert_eq!(
            std::fs::read_to_string(settings_path(&claude)).unwrap(),
            "{ broken"
        );
        assert_eq!(std::fs::read_dir(&claude).unwrap().count(), 1);
    }

    #[test]
    fn a_foreign_value_set_after_setup_stays() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        let paths = paths(dir.path());
        install(&paths, &claude, &exe(dir.path())).unwrap();
        let foreign =
            "{\n  \"statusLine\": {\n    \"type\": \"command\",\n    \"command\": \"other\"\n  }\n}\n";
        std::fs::write(settings_path(&claude), foreign).unwrap();
        assert_eq!(
            uninstall(&paths, &claude).unwrap(),
            UninstallOutcome::ChangedSinceSetup
        );
        assert_eq!(std::fs::read_to_string(settings_path(&claude)).unwrap(), foreign);
    }

    #[test]
    fn dead_binary_paths_are_repaired_without_a_new_backup() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(
            settings_path(&claude),
            r#"{"statusLine":{"type":"command","command":"/gone/disclaude statusline","padding":1}}"#,
        )
        .unwrap();
        let paths = paths(dir.path());
        let exe = exe(dir.path());
        assert_eq!(install(&paths, &claude, &exe).unwrap(), InstallOutcome::Repaired);
        let value: Value =
            serde_json::from_str(&std::fs::read_to_string(settings_path(&claude)).unwrap()).unwrap();
        assert_eq!(value["statusLine"]["command"], command_for(&exe));
        assert_eq!(value["statusLine"]["padding"], 1);
        assert!(!paths.statusline_previous_file().exists());
    }

    #[test]
    fn keeps_at_most_three_private_backups() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        std::fs::create_dir_all(&claude).unwrap();
        let paths = paths(dir.path());
        let exe = exe(dir.path());
        for _ in 0..5 {
            std::fs::write(settings_path(&claude), "{}").unwrap();
            install(&paths, &claude, &exe).unwrap();
            uninstall(&paths, &claude).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        let backups: Vec<PathBuf> = std::fs::read_dir(&claude)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().contains(BACKUP_MARK))
            .collect();
        assert_eq!(backups.len(), 3);
        #[cfg(unix)]
        for backup in backups {
            assert_eq!(fsutil::mode_of(&backup).unwrap() & 0o777, 0o600);
        }
    }

    #[cfg(unix)]
    #[test]
    fn previous_statusline_gets_the_same_input_and_never_recurses() {
        let run = |command: &str| {
            run_previous(
                &Previous {
                    version: 1,
                    status_line: Some(json!({ "type": "command", "command": command })),
                    created_file: false,
                },
                br#"{"model":{"display_name":"M"}}"#,
            )
        };
        let out = run("X=hi; cat | sed \"s/M/$X/\"").unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            r#"{"model":{"display_name":"hi"}}"#
        );
        assert!(run("/usr/local/bin/disclaude statusline").is_none());
        let started = Instant::now();
        assert!(run_shell("sleep 5", b"", Duration::from_millis(200)).is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
        let depth = run_shell(&format!("echo ${DEPTH_ENV}"), b"", PREVIOUS_TIMEOUT).unwrap();
        assert_eq!(String::from_utf8(depth).unwrap().trim(), "1");
    }
}
