use std::io::IsTerminal;
use std::process::ExitCode;
use std::sync::Mutex;

use tracing_subscriber::EnvFilter;

use crate::core::fsutil::ensure_private_dir;
use crate::core::paths::Paths;
use crate::daemon::instance::{AlreadyRunning, EXIT_ALREADY_RUNNING};
use crate::daemon::{RunOptions, run as run_daemon};

const MAX_LOG_BYTES: u64 = 1024 * 1024;

pub fn run(paths: Paths) -> ExitCode {
    init_logging(&paths);
    match run_daemon(RunOptions { paths }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.downcast_ref::<AlreadyRunning>().is_some() => {
            eprintln!("{e}");
            ExitCode::from(EXIT_ALREADY_RUNNING)
        }
        Err(e) => {
            tracing::error!("{e:#}");
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn init_logging(paths: &Paths) {
    let filter = EnvFilter::try_from_env("DISCLAUDE_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false);
    if std::io::stderr().is_terminal() {
        let _ = builder.try_init();
        return;
    }
    let log = paths.log_file();
    let _ = ensure_private_dir(&paths.state_dir);
    if std::fs::metadata(&log).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let _ = std::fs::rename(&log, log.with_extension("log.old"));
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&log) {
        Ok(file) => {
            let _ = builder.with_ansi(false).with_writer(Mutex::new(file)).try_init();
        }
        Err(_) => {
            let _ = builder.try_init();
        }
    }
}
