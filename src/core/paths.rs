use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

const APP: &str = "disclaude";

pub const ENV_CONFIG_DIR: &str = "DISCLAUDE_CONFIG_DIR";
pub const ENV_STATE_DIR: &str = "DISCLAUDE_STATE_DIR";
pub const ENV_CLAUDE_CONFIG_DIR: &str = "CLAUDE_CONFIG_DIR";

#[derive(Debug, Clone)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub state_dir: PathBuf,
}

impl Paths {
    pub fn resolve() -> Result<Self> {
        let base = directories::BaseDirs::new();
        let config_dir = match env_path(ENV_CONFIG_DIR) {
            Some(dir) => dir,
            None => base
                .as_ref()
                .map(|b| b.config_dir().join(APP))
                .context("cannot determine the config directory")?,
        };
        let state_dir = match env_path(ENV_STATE_DIR) {
            Some(dir) => dir,
            None => {
                let base = base.as_ref().context("cannot determine the state directory")?;
                base.state_dir()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| base.data_local_dir().to_path_buf())
                    .join(APP)
            }
        };
        Ok(Self {
            config_dir,
            state_dir,
        })
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }

    pub fn daemon_file(&self) -> PathBuf {
        self.state_dir.join("daemon.json")
    }

    pub fn token_file(&self) -> PathBuf {
        self.state_dir.join("token")
    }

    pub fn lock_file(&self) -> PathBuf {
        self.state_dir.join("daemon.lock")
    }

    pub fn statusline_previous_file(&self) -> PathBuf {
        self.state_dir.join("statusline-previous.json")
    }

    pub fn log_file(&self) -> PathBuf {
        self.state_dir.join("daemon.log")
    }

    /// Set when the user closed disclaude. Hooks then do not start the daemon again.
    pub fn quit_file(&self) -> PathBuf {
        self.state_dir.join("quit")
    }

    pub fn setup_state_file(&self) -> PathBuf {
        self.state_dir.join("setup.json")
    }

    pub fn quit_requested(&self) -> bool {
        self.quit_file().exists()
    }

    pub fn mark_quit(&self) -> anyhow::Result<()> {
        crate::core::fsutil::ensure_private_dir(&self.state_dir)?;
        std::fs::write(self.quit_file(), b"")?;
        Ok(())
    }

    pub fn clear_quit(&self) {
        let _ = std::fs::remove_file(self.quit_file());
    }
}

pub fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn home_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf())
}

pub fn default_claude_config_dir() -> Option<PathBuf> {
    env_path(ENV_CLAUDE_CONFIG_DIR).or_else(|| home_dir().map(|h| h.join(".claude")))
}

pub fn display_home_relative(path: &Path) -> String {
    match home_dir() {
        Some(home) => match path.strip_prefix(&home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        },
        None => path.display().to_string(),
    }
}
