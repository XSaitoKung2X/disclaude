use std::path::Path;
use std::process::ExitCode;

use crate::cli::status;
use crate::core::config::Config;
use crate::core::paths::{Paths, default_claude_config_dir};
use crate::core::time::now_ms;
use crate::discord::discovery;
use crate::setup::{
    app_entry, autostart, claude_plugin, current_exe, duplicate_hooks, settings, simplify_verbatim,
    statusline,
};

const NO_STATUSLINE_AFTER_MS: u64 = 10 * 60 * 1000;

#[derive(Default)]
struct Report {
    failures: usize,
    warnings: usize,
}

impl Report {
    fn ok(&mut self, text: impl AsRef<str>) {
        println!("  ok    {}", text.as_ref());
    }

    fn warn(&mut self, text: impl AsRef<str>) {
        self.warnings += 1;
        println!("  warn  {}", text.as_ref());
    }

    fn fail(&mut self, text: impl AsRef<str>) {
        self.failures += 1;
        println!("  fail  {}", text.as_ref());
    }
}

pub fn run(paths: &Paths) -> ExitCode {
    let mut r = Report::default();
    println!("disclaude {} doctor", crate::VERSION);

    let exe = current_exe().ok();
    match claude_plugin::find_on_path("disclaude") {
        Some(found) => {
            let found = found.canonicalize().map(simplify_verbatim).unwrap_or(found);
            if exe.as_deref().is_some_and(|e| e != found) {
                r.warn(format!(
                    "`disclaude` on PATH is {}, not this binary. The hooks use the one on PATH.",
                    found.display()
                ));
            } else {
                r.ok(format!("disclaude is on PATH ({})", found.display()));
            }
        }
        None => r.fail("disclaude is not on PATH, so the Claude Code hooks cannot run it"),
    }

    let config = match Config::load(&paths.config_file()) {
        Ok(config) => {
            r.ok(format!("config: {}", paths.config_file().display()));
            Some(config)
        }
        Err(e) => {
            r.fail(format!("{e:#}"));
            None
        }
    };

    let shell_claude_dir = default_claude_config_dir();
    let claude_dir = config
        .as_ref()
        .and_then(|c| c.claude.config_dir.clone())
        .or_else(|| shell_claude_dir.clone());
    match (&claude_dir, &shell_claude_dir) {
        (Some(daemon), Some(shell)) if !same(daemon, shell) => r.warn(format!(
            "this shell uses the Claude Code config {}, but disclaude reads {}. Run `disclaude setup` here if this shell is the right one.",
            shell.display(),
            daemon.display()
        )),
        (Some(dir), _) if dir.is_dir() => r.ok(format!("Claude Code config: {}", dir.display())),
        (Some(dir), _) => r.warn(format!("{} does not exist yet, start Claude Code once", dir.display())),
        (None, _) => r.fail("cannot determine the Claude Code config directory"),
    }

    check_plugin(&mut r, claude_dir.as_deref());

    let status = status::fetch(paths).ok();
    match &status {
        Some(s) if s.version != crate::VERSION => r.warn(format!(
            "the daemon runs disclaude {} but this binary is {}. Run `disclaude setup` to restart it.",
            s.version,
            crate::VERSION
        )),
        Some(s) => r.ok(format!("daemon running on 127.0.0.1:{} (pid {})", s.port, s.pid)),
        None if paths.quit_requested() => {
            r.ok("disclaude is closed by the user. Start it from the app menu.")
        }
        None => r.fail("disclaude is not running. Start it from the app menu or with `disclaude start`."),
    }
    if let Some(s) = &status {
        for warning in s
            .snapshot
            .warnings
            .iter()
            .filter(|w| !w.code.starts_with("presence-"))
        {
            r.warn(&warning.message);
        }
    }

    let unreachable = status.as_ref().and_then(|s| {
        s.snapshot
            .warnings
            .iter()
            .find(|w| w.code == "presence-unavailable")
            .map(|w| w.message.clone())
    });
    check_discord(&mut r, config.as_ref(), unreachable);
    check_autostart(&mut r);
    if let Some(dir) = &claude_dir {
        check_statusline(&mut r, dir, status.as_ref());
    }

    println!("{} problem(s), {} warning(s)", r.failures, r.warnings);
    if r.failures > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn same(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    canon(a) == canon(b)
}

fn check_plugin(r: &mut Report, claude_dir: Option<&Path>) {
    match claude_plugin::claude_bin() {
        Some(bin) => match claude_plugin::state(&bin) {
            Ok(state) if state.installed && state.enabled => r.ok(format!(
                "Claude Code plugin {} is enabled",
                claude_plugin::PLUGIN_ID
            )),
            Ok(state) if state.installed => r.fail(format!(
                "the Claude Code plugin is disabled, run `claude plugin enable {}`",
                claude_plugin::PLUGIN_ID
            )),
            Ok(_) => r.fail(format!(
                "the Claude Code plugin is not installed, run `disclaude setup`. {}",
                crate::setup::LOCAL_MARKETPLACE_HINT
            )),
            Err(e) => r.warn(format!("cannot ask the claude CLI about plugins: {e:#}")),
        },
        None => r.warn("the claude CLI is not on PATH, cannot check the plugin"),
    }
    if let Some(dir) = claude_dir {
        for duplicate in duplicate_hooks(dir) {
            r.warn(duplicate);
        }
    }
}

fn check_discord(r: &mut Report, config: Option<&Config>, unreachable: Option<String>) {
    if let Some(config) = config {
        if !config.discord.enabled {
            r.warn("Discord presence is disabled in config.json");
            return;
        }
        if config.discord.client_id.is_none() {
            r.fail("discord.clientId is not set in config.json (see docs/discord.md)");
        }
    }
    #[cfg(windows)]
    {
        let found = discovery::windows_pipe_candidates(discovery::process_env)
            .into_iter()
            .any(|pipe| Path::new(&pipe).exists());
        if let (true, Some(message)) = (found, &unreachable) {
            r.warn(message);
        } else if found {
            r.ok("Discord is running");
        } else {
            r.warn("no Discord pipe found. Is the Discord desktop app running?");
        }
    }
    #[cfg(unix)]
    match discovery::usable_unix_sockets(discovery::process_env).first() {
        Some(socket) => match unreachable {
            Some(message) => r.warn(message),
            None => r.ok(format!("Discord socket: {}", socket.display())),
        },
        None => {
            let searched: Vec<String> = discovery::search_roots(discovery::process_env)
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            r.warn(format!(
                "no Discord socket found in {} (including Flatpak and Snap app folders). Is the Discord desktop app or a client with Rich Presence running? For the browser see docs/discord.md (arRPC).",
                searched.join(", ")
            ));
        }
    }
}

fn check_autostart(r: &mut Report) {
    if autostart::legacy_present() {
        r.warn("the systemd service or LaunchAgent of an older disclaude is still set up. Run `disclaude setup` to replace it.");
    }
    match autostart::installed() {
        Some(installed) => match &installed.binary {
            Some(binary) if !binary.exists() => r.fail(format!(
                "autostart points to {}, which no longer exists. Run `disclaude setup` to fix it.",
                binary.display()
            )),
            _ => r.ok(format!("autostart: {}", installed.describe())),
        },
        None => r.ok("autostart is off (turn it on in the dashboard)"),
    }
    match app_entry::installed() {
        Some(path) => r.ok(format!("app entry: {}", path.display())),
        None => r.warn("disclaude is not in the app menu. Run `disclaude setup` to add it."),
    }
}

fn check_statusline(r: &mut Report, claude_dir: &Path, status: Option<&status::StatusResponse>) {
    let path = statusline::settings_path(claude_dir);
    let file = match settings::SettingsFile::read(&path) {
        Ok(file) => file,
        Err(e) => {
            r.warn(format!("{e:#}"));
            return;
        }
    };
    let Some(command) = statusline::ours(file.status_line()) else {
        return;
    };
    if let Some(binary) = statusline::binary_of(command).filter(|b| !b.exists()) {
        r.fail(format!(
            "the statusline points to {}, which no longer exists. Run `disclaude setup` to fix it.",
            binary.display()
        ));
        return;
    }
    r.ok("statusline integration is set up");
    let cwd = std::env::current_dir().ok();
    for file in statusline::overriding_files(cwd.as_deref()) {
        r.warn(format!(
            "{} sets its own statusLine, which wins over disclaude",
            file.display()
        ));
    }
    if let Some(status) = status {
        let now = now_ms();
        let snapshot = &status.snapshot;
        let long_running = snapshot
            .sessions
            .iter()
            .any(|s| s.activity.is_working() && now.saturating_sub(s.started_at) > NO_STATUSLINE_AFTER_MS);
        let stale = snapshot
            .limits
            .as_ref()
            .is_none_or(|l| now.saturating_sub(l.updated_at) > NO_STATUSLINE_AFTER_MS);
        if long_running && stale {
            r.warn("no statusline data for 10 minutes although a session is active. Another statusLine setting may win.");
        }
    }
}
