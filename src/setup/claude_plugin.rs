use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::core::paths::env_path;

pub const PLUGIN_ID: &str = "disclaude@disclaude";
pub const MARKETPLACE: &str = "disclaude";
pub const DEFAULT_SOURCE: &str = "XSaitoKung2X/disclaude";
pub const ENV_CLAUDE_BIN: &str = "DISCLAUDE_CLAUDE_BIN";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PluginState {
    pub marketplace: bool,
    pub installed: bool,
    pub enabled: bool,
}

pub fn claude_bin() -> Option<PathBuf> {
    env_path(ENV_CLAUDE_BIN).or_else(|| find_on_path("claude"))
}

pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    let names: Vec<OsString> = if cfg!(windows) {
        let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".into());
        exts.split(';')
            .filter(|e| !e.is_empty())
            .map(|e| format!("{name}{}", e.to_ascii_lowercase()).into())
            .collect()
    } else {
        vec![name.into()]
    };
    std::env::split_paths(&paths)
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| p.is_file())
}

fn run(bin: &PathBuf, args: &[&str]) -> Result<String> {
    let output = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("cannot run {}", bin.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "`claude {}` failed: {}",
            args.join(" "),
            stderr.lines().last().unwrap_or("no output").trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn json_list(bin: &PathBuf, args: &[&str]) -> Result<Vec<Value>> {
    let text = run(bin, args)?;
    let start = text.find('[').context("unexpected output from the claude CLI")?;
    let value: Value =
        serde_json::from_str(&text[start..]).context("unexpected output from the claude CLI")?;
    Ok(value.as_array().cloned().unwrap_or_default())
}

pub fn state(bin: &PathBuf) -> Result<PluginState> {
    let marketplaces = json_list(bin, &["plugin", "marketplace", "list", "--json"])?;
    let plugins = json_list(bin, &["plugin", "list", "--json"])?;
    let plugin = plugins
        .iter()
        .find(|p| p.get("id").and_then(Value::as_str) == Some(PLUGIN_ID));
    Ok(PluginState {
        marketplace: marketplaces
            .iter()
            .any(|m| m.get("name").and_then(Value::as_str) == Some(MARKETPLACE)),
        installed: plugin.is_some(),
        enabled: plugin
            .and_then(|p| p.get("enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

pub fn install(bin: &PathBuf, source: &str) -> Result<Vec<String>> {
    let mut done = Vec::new();
    let current = state(bin)?;
    if !current.marketplace {
        run(bin, &["plugin", "marketplace", "add", source])?;
        done.push(format!("added the plugin marketplace {source}"));
    }
    if !current.installed {
        run(bin, &["plugin", "install", PLUGIN_ID])?;
        done.push(format!("installed the Claude Code plugin {PLUGIN_ID}"));
    } else if !current.enabled {
        run(bin, &["plugin", "enable", PLUGIN_ID])?;
        done.push(format!("enabled the Claude Code plugin {PLUGIN_ID}"));
    }
    Ok(done)
}

pub fn uninstall(bin: &PathBuf) -> Result<Vec<String>> {
    let mut done = Vec::new();
    let current = state(bin)?;
    if current.installed {
        run(bin, &["plugin", "uninstall", PLUGIN_ID])?;
        done.push(format!("uninstalled the Claude Code plugin {PLUGIN_ID}"));
    }
    if current.marketplace {
        run(bin, &["plugin", "marketplace", "remove", MARKETPLACE])?;
        done.push("removed the plugin marketplace".to_string());
    }
    Ok(done)
}
