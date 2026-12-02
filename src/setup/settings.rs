use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};

use crate::core::fsutil;

pub struct SettingsFile {
    pub path: PathBuf,
    pub exists: bool,
    pub root: Map<String, Value>,
}

impl SettingsFile {
    pub fn read(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    path: path.to_path_buf(),
                    exists: false,
                    root: Map::new(),
                });
            }
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
        };
        let value: Value = serde_json::from_str(&text)
            .with_context(|| format!("{} is not valid JSON, nothing was changed", path.display()))?;
        let Value::Object(root) = value else {
            bail!("{} is not a JSON object, nothing was changed", path.display());
        };
        Ok(Self {
            path: path.to_path_buf(),
            exists: true,
            root,
        })
    }

    pub fn status_line(&self) -> Option<&Value> {
        self.root.get("statusLine")
    }

    pub fn write(&self) -> Result<()> {
        let mut text = serde_json::to_string_pretty(&self.root)?;
        text.push('\n');
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let private = !self.exists || is_private(&self.path);
        fsutil::write_atomic(&self.path, text.as_bytes(), private)
    }
}

#[cfg(unix)]
fn is_private(path: &Path) -> bool {
    fsutil::mode_of(path).is_some_and(|mode| mode & 0o077 == 0)
}

#[cfg(not(unix))]
fn is_private(_path: &Path) -> bool {
    true
}

pub fn hook_commands(settings: &Map<String, Value>) -> Vec<String> {
    let mut found = Vec::new();
    if let Some(Value::Object(events)) = settings.get("hooks") {
        for groups in events.values() {
            for group in groups.as_array().into_iter().flatten() {
                for hook in group.get("hooks").and_then(Value::as_array).into_iter().flatten() {
                    if let Some(command) = hook.get("command").and_then(Value::as_str) {
                        found.push(command.to_string());
                    }
                }
            }
        }
    }
    found
}

pub fn managed_settings_files() -> Vec<PathBuf> {
    let base: Option<PathBuf> = if cfg!(target_os = "macos") {
        Some("/Library/Application Support/ClaudeCode".into())
    } else if cfg!(windows) {
        std::env::var_os("ProgramFiles")
            .map(|p| PathBuf::from(p).join("ClaudeCode"))
            .or_else(|| Some(r"C:\Program Files\ClaudeCode".into()))
    } else {
        Some("/etc/claude-code".into())
    };
    let Some(base) = base else { return Vec::new() };
    let mut files = vec![base.join("managed-settings.json")];
    if let Ok(entries) = std::fs::read_dir(base.join("managed-settings.d")) {
        let mut extra: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        extra.sort();
        files.extend(extra);
    }
    files
}

pub fn project_settings_files(dir: &Path) -> Vec<PathBuf> {
    vec![
        dir.join(".claude").join("settings.json"),
        dir.join(".claude").join("settings.local.json"),
    ]
}
