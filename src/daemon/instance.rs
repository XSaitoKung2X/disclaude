use std::fs::{File, OpenOptions};
use std::io::Write;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::core::fsutil::{ensure_private_dir, write_private_atomic};
use crate::core::paths::Paths;

pub const EXIT_ALREADY_RUNNING: u8 = 3;

#[derive(Debug)]
pub struct AlreadyRunning;

impl std::fmt::Display for AlreadyRunning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "disclaude daemon is already running")
    }
}

impl std::error::Error for AlreadyRunning {}

pub struct InstanceLock {
    _file: File,
}

impl InstanceLock {
    pub fn acquire(paths: &Paths) -> Result<Self> {
        ensure_private_dir(&paths.state_dir)?;
        let mut file = open_lock_file(paths)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Err(AlreadyRunning.into()),
            Err(std::fs::TryLockError::Error(e)) => {
                return Err(e).context("cannot lock the daemon lock file");
            }
        }
        file.set_len(0)?;
        write!(file, "{}", std::process::id())?;
        file.flush()?;
        Ok(Self { _file: file })
    }
}

fn open_lock_file(paths: &Paths) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(paths.lock_file())
        .with_context(|| format!("cannot open {}", paths.lock_file().display()))
}

pub fn is_running(paths: &Paths) -> bool {
    let Ok(file) = open_lock_file(paths) else {
        return false;
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(std::fs::TryLockError::WouldBlock) => true,
        Err(std::fs::TryLockError::Error(_)) => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonInfo {
    pub port: u16,
    pub pid: u32,
    pub version: String,
}

impl DaemonInfo {
    pub fn new(port: u16) -> Self {
        Self {
            port,
            pid: std::process::id(),
            version: crate::VERSION.to_string(),
        }
    }

    pub fn write(&self, paths: &Paths) -> Result<()> {
        write_private_atomic(&paths.daemon_file(), &serde_json::to_vec_pretty(self)?)
    }

    pub fn read(paths: &Paths) -> Result<Self> {
        let text = std::fs::read_to_string(paths.daemon_file()).context("daemon is not running")?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn remove(paths: &Paths) {
        let _ = std::fs::remove_file(paths.daemon_file());
    }
}

pub fn read_token(paths: &Paths) -> Result<String> {
    let token = std::fs::read_to_string(paths.token_file()).context("cannot read the daemon token")?;
    let token = token.trim().to_string();
    if token.len() < 32 {
        bail!("invalid daemon token");
    }
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(dir: &std::path::Path) -> Paths {
        Paths {
            config_dir: dir.join("config"),
            state_dir: dir.join("state"),
        }
    }

    #[test]
    fn second_lock_fails_and_released_lock_can_be_taken_over() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let first = InstanceLock::acquire(&paths).unwrap();
        assert!(is_running(&paths));
        let err = InstanceLock::acquire(&paths).err().unwrap();
        assert!(err.downcast_ref::<AlreadyRunning>().is_some());
        drop(first);
        assert!(!is_running(&paths));
        std::fs::write(paths.lock_file(), "999999").unwrap();
        assert!(InstanceLock::acquire(&paths).is_ok());
    }
}
