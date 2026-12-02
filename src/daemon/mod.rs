mod config_watch;
pub mod instance;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::net::TcpListener;
use tokio::sync::{Notify, mpsc, watch};

use crate::claude::transcript::validate_transcript_path;
use crate::claude::watcher::{self, projects_dir};
use crate::core::config::Config;
use crate::core::event::{HookEvent, StatuslineEvent};
use crate::core::paths::{Paths, default_claude_config_dir};
use crate::core::session::Timing;
use crate::core::snapshot::Snapshot;
use crate::core::store::Store;
use crate::core::time::now_ms;
use crate::daemon::instance::{DaemonInfo, InstanceLock};
use crate::server::auth::AuthState;

pub struct Shared {
    pub paths: Paths,
    pub claude_dir: PathBuf,
    pub port: u16,
    pub auth: AuthState,
    store: Mutex<Store>,
    config: watch::Sender<Arc<Config>>,
    snapshot: watch::Sender<Arc<Snapshot>>,
    dirty: Notify,
    shutdown: watch::Sender<bool>,
    transcript_hints: mpsc::UnboundedSender<PathBuf>,
}

impl Shared {
    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn config(&self) -> Arc<Config> {
        self.config.borrow().clone()
    }

    pub fn subscribe_config(&self) -> watch::Receiver<Arc<Config>> {
        self.config.subscribe()
    }

    pub fn set_config(&self, config: Config) {
        self.config.send_replace(Arc::new(config));
        self.mark_dirty();
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.borrow().clone()
    }

    pub fn subscribe_snapshot(&self) -> watch::Receiver<Arc<Snapshot>> {
        self.snapshot.subscribe()
    }

    pub fn mark_dirty(&self) {
        self.dirty.notify_one();
    }

    pub fn shutdown_signal(&self) -> watch::Receiver<bool> {
        self.shutdown.subscribe()
    }

    pub fn request_shutdown(&self) {
        self.shutdown.send_replace(true);
    }

    pub fn ingest_hook(&self, event: HookEvent) {
        let now = now_ms();
        let config = self.config();
        if let Some(raw) = &event.transcript_path
            && let Some(path) = validate_transcript_path(&projects_dir(&self.claude_dir), raw)
        {
            let _ = self.transcript_hints.send(path);
        }
        let mut store = self.store();
        store.set_warning(
            "claude-config-mismatch",
            event
                .config_dir
                .as_deref()
                .filter(|dir| !same_dir(dir, &self.claude_dir))
                .map(|dir| {
                    format!(
                        "Claude Code uses {dir}, but the daemon reads {}. Run `disclaude setup` from the shell that runs Claude Code.",
                        self.claude_dir.display()
                    )
                }),
        );
        store.set_warning(
            "version-mismatch",
            (event.version != crate::VERSION).then(|| {
                format!(
                    "The hook runs disclaude {} but the daemon runs {}. Restart the daemon.",
                    event.version,
                    crate::VERSION
                )
            }),
        );
        store.apply_hook(&event, &config.states, now);
        drop(store);
        self.mark_dirty();
    }

    pub fn ingest_statusline(&self, event: StatuslineEvent) {
        self.store().apply_statusline(&event, now_ms());
        self.mark_dirty();
    }
}

fn same_dir(reported: &str, ours: &std::path::Path) -> bool {
    let reported = PathBuf::from(reported);
    let canon = |p: &std::path::Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    canon(&reported) == canon(ours)
}

pub fn resolve_claude_dir(config: &Config) -> Result<PathBuf> {
    config
        .claude
        .config_dir
        .clone()
        .or_else(default_claude_config_dir)
        .context("cannot determine the Claude Code config directory")
}

pub struct RunOptions {
    pub paths: Paths,
}

pub fn run(options: RunOptions) -> Result<()> {
    let paths = options.paths;
    let lock = InstanceLock::acquire(&paths)?;
    // A running daemon means disclaude is open, however it was started.
    paths.clear_quit();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    runtime.block_on(run_async(paths, lock))
}

async fn run_async(paths: Paths, lock: InstanceLock) -> Result<()> {
    let config = Config::load(&paths.config_file())?;
    let claude_dir = resolve_claude_dir(&config)?;
    let listener = bind(config.server.port).await?;
    let port = listener.local_addr()?.port();
    let auth = AuthState::new(port);
    let (hint_tx, hint_rx) = mpsc::unbounded_channel();
    let (shutdown, _) = watch::channel(false);
    let shared = Arc::new(Shared {
        paths: paths.clone(),
        claude_dir,
        port,
        auth,
        store: Mutex::new(Store::default()),
        config: watch::channel(Arc::new(config)).0,
        snapshot: watch::channel(Arc::new(Snapshot::default())).0,
        dirty: Notify::new(),
        shutdown,
        transcript_hints: hint_tx,
    });
    shared.auth.write_token(&paths)?;
    DaemonInfo::new(port).write(&paths)?;
    tracing::info!(
        "disclaude {} listening on 127.0.0.1:{port}, reading {}",
        crate::VERSION,
        shared.claude_dir.display()
    );

    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(publish_snapshots(shared.clone()));
    tasks.spawn(watcher::run(shared.clone(), hint_rx));
    tasks.spawn(config_watch::run(shared.clone()));
    tasks.spawn(crate::server::serve(shared.clone(), listener));
    crate::plugin::start_all(shared.clone(), &mut tasks);

    let mut shutdown_rx = shared.shutdown_signal();
    tokio::select! {
        _ = shutdown_rx.changed() => {}
        _ = wait_for_signal() => shared.request_shutdown(),
    }
    let _ = tokio::time::timeout(Duration::from_secs(3), async {
        while tasks.join_next().await.is_some() {}
    })
    .await;
    DaemonInfo::remove(&paths);
    drop(lock);
    Ok(())
}

async fn bind(preferred: u16) -> Result<TcpListener> {
    match TcpListener::bind(("127.0.0.1", preferred)).await {
        Ok(listener) => Ok(listener),
        Err(e) => {
            tracing::warn!("port {preferred} unavailable ({e}), using a free port");
            Ok(TcpListener::bind(("127.0.0.1", 0)).await?)
        }
    }
}

async fn wait_for_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = match signal(SignalKind::terminate()) {
            Ok(s) => s,
            Err(_) => return std::future::pending().await,
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

async fn publish_snapshots(shared: Arc<Shared>) {
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    let mut shutdown = shared.shutdown_signal();
    loop {
        tokio::select! {
            _ = interval.tick() => {}
            _ = shared.dirty.notified() => {}
            _ = shutdown.changed() => break,
        }
        let config = shared.config();
        let timing = Timing::from(&config.states);
        let now = now_ms();
        let snapshot = {
            let mut store = shared.store();
            store.tick(now, &timing);
            store.snapshot(now, &timing)
        };
        shared.snapshot.send_if_modified(|current| {
            if **current == snapshot {
                false
            } else {
                *current = Arc::new(snapshot);
                true
            }
        });
    }
}
