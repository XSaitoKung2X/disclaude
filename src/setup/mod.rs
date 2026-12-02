pub mod app_entry;
pub mod autostart;
pub mod claude_plugin;
pub mod settings;
pub mod statusline;

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::cli::hook::spawn_detached_daemon;
use crate::cli::status;
use crate::core::config::{Config, SessionNames};
use crate::core::fsutil;
use crate::core::http_client;
use crate::core::paths::{Paths, default_claude_config_dir};
use crate::daemon::instance::{self, DaemonInfo, read_token};

pub const LOCAL_MARKETPLACE_HINT: &str = "If the GitHub repository is not reachable (for example before it is public), install from a checkout: `disclaude setup --marketplace <root of the disclaude checkout>`.";

#[derive(Args, Debug, Default)]
pub struct SetupArgs {
    /// Also show disclaude in the Claude Code statusline to read plan limits and context usage
    #[arg(long)]
    pub statusline: bool,
    /// Start disclaude at login
    #[arg(long, conflicts_with = "no_autostart")]
    pub autostart: bool,
    /// Do not start disclaude at login (removes an existing autostart entry)
    #[arg(long)]
    pub no_autostart: bool,
    /// Show session names (your /rename title or the project folder) in Discord
    #[arg(long, conflicts_with = "no_session_names")]
    pub session_names: bool,
    /// Do not show session names in Discord
    #[arg(long)]
    pub no_session_names: bool,
    /// Do not install the Claude Code plugin with the claude CLI
    #[arg(long)]
    pub no_plugin: bool,
    /// Plugin marketplace source: GitHub owner/repo, git URL or local path
    #[arg(long, default_value = claude_plugin::DEFAULT_SOURCE)]
    pub marketplace: String,
}

/// Answers given during an interactive setup, so a later setup does not ask again.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SetupState {
    asked_autostart: bool,
    asked_session_names: bool,
}

impl SetupState {
    fn load(paths: &Paths) -> Self {
        std::fs::read(paths.setup_state_file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self, paths: &Paths) -> Result<()> {
        fsutil::ensure_private_dir(&paths.state_dir)?;
        fsutil::write_atomic(&paths.setup_state_file(), &serde_json::to_vec_pretty(self)?, true)
    }
}

fn interactive() -> bool {
    std::env::var("DISCLAUDE_ASSUME_TTY").is_ok_and(|v| v == "1")
        || (std::io::stdin().is_terminal() && std::io::stdout().is_terminal())
}

fn ask(question: &str) -> bool {
    print!("  {question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

#[derive(Args, Debug, Default)]
pub struct UninstallArgs {
    /// Keep the Claude Code plugin installed
    #[arg(long)]
    pub keep_plugin: bool,
}

fn say(text: impl AsRef<str>) {
    println!("  {}", text.as_ref());
}

fn warn(text: impl AsRef<str>) {
    println!("  warning: {}", text.as_ref());
}

pub fn current_exe() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("cannot determine the path of this binary")?;
    Ok(exe.canonicalize().map(simplify_verbatim).unwrap_or(exe))
}

/// `canonicalize` on Windows returns `\\?\C:\…` paths, which do not belong in registry values or settings.
pub fn simplify_verbatim(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text
        .strip_prefix(r"\\?\")
        .filter(|r| r.as_bytes().get(1) == Some(&b':'))
    {
        PathBuf::from(rest)
    } else {
        path
    }
}

pub fn setup(paths: &Paths, args: &SetupArgs) -> Result<()> {
    let exe = current_exe()?;
    let claude_dir =
        default_claude_config_dir().context("cannot determine the Claude Code config directory")?;
    println!("Setting up disclaude {}", crate::VERSION);

    let config_path = paths.config_file();
    let mut config = Config::load(&config_path).context("fix config.json first")?;
    if config.claude.config_dir.as_deref() != Some(claude_dir.as_path()) {
        config.claude.config_dir = Some(claude_dir.clone());
        config.save(&config_path)?;
        say(format!("Claude Code config directory: {}", claude_dir.display()));
    }

    if args.no_plugin {
        say("skipped the Claude Code plugin (--no-plugin)");
    } else {
        match claude_plugin::claude_bin() {
            Some(bin) => match claude_plugin::install(&bin, &args.marketplace) {
                Ok(done) if done.is_empty() => say("the Claude Code plugin is already installed"),
                Ok(done) => done.iter().for_each(say),
                Err(e) => warn(format!(
                    "{e:#}\n  Install it inside Claude Code: /plugin marketplace add {} and /plugin install {}\n  {LOCAL_MARKETPLACE_HINT}",
                    args.marketplace,
                    claude_plugin::PLUGIN_ID
                )),
            },
            None => warn(format!(
                "the claude CLI was not found. Inside Claude Code run: /plugin marketplace add {} and /plugin install {}",
                args.marketplace,
                claude_plugin::PLUGIN_ID
            )),
        }
    }
    for duplicate in duplicate_hooks(&claude_dir) {
        warn(duplicate);
    }

    let settings_path = statusline::settings_path(&claude_dir);
    let current = settings::SettingsFile::read(&settings_path).ok();
    let ours_now = current
        .as_ref()
        .and_then(|s| statusline::ours(s.status_line()))
        .is_some();
    if args.statusline || ours_now {
        match statusline::install(paths, &claude_dir, &exe)? {
            statusline::InstallOutcome::Installed { backup } => {
                say(format!("statusline set in {}", settings_path.display()));
                if let Some(backup) = backup {
                    say(format!("backup: {}", backup.display()));
                }
            }
            statusline::InstallOutcome::Repaired => say("statusline now points to this binary"),
            statusline::InstallOutcome::AlreadyInstalled => {
                if args.statusline {
                    say("statusline is already set up")
                }
            }
        }
        let cwd = std::env::current_dir().ok();
        for file in statusline::overriding_files(cwd.as_deref()) {
            warn(format!(
                "{} also sets statusLine and wins over your user settings, so disclaude gets no plan limits there",
                file.display()
            ));
        }
    }

    paths.clear_quit();
    if autostart::legacy_present() {
        stop_daemon(paths);
        match autostart::migrate_legacy() {
            Ok(done) => done.iter().for_each(say),
            Err(e) => warn(format!("old autostart: {e:#}")),
        }
    }
    match app_entry::install(&exe) {
        Ok(done) => done.iter().for_each(say),
        Err(e) => warn(format!("app entry: {e:#}")),
    }

    let mut state = SetupState::load(paths);
    let wanted = if args.autostart || args.no_autostart {
        state.asked_autostart = true;
        Some(args.autostart)
    } else if autostart::installed().is_some() {
        Some(true)
    } else if !state.asked_autostart && interactive() {
        state.asked_autostart = true;
        Some(ask("Start disclaude at login?"))
    } else {
        None
    };
    let result = match wanted {
        Some(true) => autostart::install(&exe),
        Some(false) => autostart::uninstall(),
        None => Ok(vec![
            "disclaude does not start at login. Turn it on in the dashboard if you like.".to_string(),
        ]),
    };
    match result {
        Ok(done) => done.iter().for_each(say),
        Err(e) => warn(format!("autostart: {e:#}")),
    }

    let names = if args.session_names || args.no_session_names {
        state.asked_session_names = true;
        Some(args.session_names)
    } else if !state.asked_session_names
        && config.presence.session_names == SessionNames::Off
        && interactive()
    {
        state.asked_session_names = true;
        Some(ask(
            "Show session names (your /rename title or the project folder) in Discord? Everyone who sees your profile can read them.",
        ))
    } else {
        None
    };
    if let Some(show) = names {
        let mut config = Config::load(&config_path)?;
        let value = if show {
            SessionNames::TitleProject
        } else {
            SessionNames::Off
        };
        if config.presence.session_names != value {
            config.presence.session_names = value;
            config.save(&config_path)?;
        }
        say(if show {
            "Discord shows session names"
        } else {
            "Discord shows no session names"
        });
    }
    if let Err(e) = state.save(paths) {
        warn(format!(
            "cannot save {}: {e:#}",
            paths.setup_state_file().display()
        ));
    }

    if let Ok(status) = status::fetch(paths)
        && status.version != crate::VERSION
    {
        say(format!(
            "restarting the daemon ({} -> {})",
            status.version,
            crate::VERSION
        ));
        stop_daemon(paths);
    }
    if !instance::is_running(paths) {
        spawn_detached_daemon()?;
    }
    if wait_until(Duration::from_secs(5), || status::fetch(paths).is_ok()) {
        say("the daemon is running");
    } else {
        warn("the daemon did not start, run `disclaude doctor`");
    }
    if Config::load(&config_path)
        .ok()
        .and_then(|c| c.discord.client_id)
        .is_none()
    {
        warn("set discord.clientId in config.json to show the presence in Discord (see docs/discord.md)");
    }
    say(format!("config: {}", config_path.display()));
    println!("Done. Open disclaude from your app menu. `disclaude doctor` checks the installation.");
    Ok(())
}

pub fn uninstall(paths: &Paths, args: &UninstallArgs) -> Result<()> {
    println!("Removing disclaude");
    let claude_dir = Config::load(&paths.config_file())
        .ok()
        .and_then(|c| c.claude.config_dir)
        .or_else(default_claude_config_dir)
        .context("cannot determine the Claude Code config directory")?;

    match autostart::uninstall() {
        Ok(done) => done.iter().for_each(say),
        Err(e) => warn(format!("autostart: {e:#}")),
    }
    if stop_daemon(paths) {
        say("stopped the daemon");
    }
    match autostart::migrate_legacy() {
        Ok(done) => done.iter().for_each(say),
        Err(e) => warn(format!("old autostart: {e:#}")),
    }
    match app_entry::uninstall() {
        Ok(done) => done.iter().for_each(say),
        Err(e) => warn(format!("app entry: {e:#}")),
    }

    match statusline::uninstall(paths, &claude_dir) {
        Ok(statusline::UninstallOutcome::Restored) => say("restored the previous statusline"),
        Ok(statusline::UninstallOutcome::ChangedSinceSetup) => warn(
            "statusLine in settings.json was changed after setup and is left as it is. The backups next to settings.json hold the old value.",
        ),
        Ok(statusline::UninstallOutcome::NotInstalled) => {}
        Err(e) => warn(format!("statusline: {e:#}")),
    }

    if !args.keep_plugin {
        match claude_plugin::claude_bin() {
            Some(bin) => match claude_plugin::uninstall(&bin) {
                Ok(done) => done.iter().for_each(say),
                Err(e) => warn(format!("{e:#}")),
            },
            None => warn(format!(
                "the claude CLI was not found. Inside Claude Code run: /plugin uninstall {}",
                claude_plugin::PLUGIN_ID
            )),
        }
    }
    say(format!(
        "kept your settings in {} and {}",
        paths.config_dir.display(),
        paths.state_dir.display()
    ));
    println!("Done.");
    Ok(())
}

pub fn stop_daemon(paths: &Paths) -> bool {
    if !instance::is_running(paths) {
        return false;
    }
    if let (Ok(info), Ok(token)) = (DaemonInfo::read(paths), read_token(paths)) {
        let _ = http_client::request(
            info.port,
            "POST",
            "/v1/shutdown",
            Some(&token),
            Some("{}"),
            Duration::from_secs(2),
        );
    }
    wait_until(Duration::from_secs(5), || !instance::is_running(paths))
}

pub fn wait_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn duplicate_hooks(claude_dir: &Path) -> Vec<String> {
    let mut files = vec![statusline::settings_path(claude_dir)];
    if let Ok(cwd) = std::env::current_dir() {
        files.extend(settings::project_settings_files(&cwd));
    }
    files
        .into_iter()
        .filter_map(|path| {
            let file = settings::SettingsFile::read(&path).ok()?;
            settings::hook_commands(&file.root)
                .iter()
                .any(|c| statusline::is_disclaude_command(c) && c.contains("hook"))
                .then(|| {
                    format!(
                        "{} also runs `disclaude hook`. With the plugin installed every event arrives twice, remove the entry there.",
                        path.display()
                    )
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_the_verbatim_prefix_of_drive_and_unc_paths() {
        let simple = |p: &str| simplify_verbatim(PathBuf::from(p)).to_str().unwrap().to_string();
        assert_eq!(
            simple(r"\\?\C:\Program Dir\disclaude.exe"),
            r"C:\Program Dir\disclaude.exe"
        );
        assert_eq!(simple(r"\\?\UNC\server\share\d.exe"), r"\\server\share\d.exe");
        assert_eq!(simple(r"\\?\Volume{x}\d.exe"), r"\\?\Volume{x}\d.exe");
        assert_eq!(simple("/usr/bin/disclaude"), "/usr/bin/disclaude");
    }
}
