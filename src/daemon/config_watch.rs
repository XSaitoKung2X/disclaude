use std::sync::Arc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use tokio::sync::mpsc;

use crate::core::config::Config;
use crate::daemon::Shared;

const FALLBACK_POLL: Duration = Duration::from_secs(5);
const DEBOUNCE: Duration = Duration::from_millis(150);

pub async fn run(shared: Arc<Shared>) {
    let file = shared.paths.config_file();
    let dir = shared.paths.config_dir.clone();
    let _ = std::fs::create_dir_all(&dir);
    let (tx, mut rx) = mpsc::unbounded_channel::<()>();
    let file_name = file.file_name().map(|n| n.to_os_string());
    let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res
            && event
                .paths
                .iter()
                .any(|p| p.file_name().map(|n| n.to_os_string()) == file_name)
        {
            let _ = tx.send(());
        }
    })
    .and_then(|mut w| w.watch(&dir, RecursiveMode::NonRecursive).map(|_| w));
    if let Err(e) = &watcher {
        tracing::warn!("cannot watch the config file, polling instead: {e}");
    }
    let mut poll = tokio::time::interval(FALLBACK_POLL);
    let mut last_text = std::fs::read_to_string(&file).ok();
    let mut shutdown = shared.shutdown_signal();
    loop {
        tokio::select! {
            Some(()) = rx.recv() => tokio::time::sleep(DEBOUNCE).await,
            _ = poll.tick() => {}
            _ = shutdown.changed() => break,
        }
        while rx.try_recv().is_ok() {}
        let text = std::fs::read_to_string(&file).ok();
        if text == last_text {
            continue;
        }
        last_text = text;
        reload(&shared);
    }
    drop(watcher);
}

pub fn reload(shared: &Shared) {
    match Config::load(&shared.paths.config_file()) {
        Ok(config) => {
            shared.store().set_warning("config-invalid", None);
            if *shared.config() != config {
                tracing::info!("configuration reloaded");
                shared.set_config(config);
            }
        }
        Err(e) => {
            tracing::warn!("keeping the previous configuration: {e:#}");
            shared.store().set_warning(
                "config-invalid",
                Some(format!(
                    "config.json is invalid, the previous configuration stays active: {e:#}"
                )),
            );
            shared.mark_dirty();
        }
    }
}
