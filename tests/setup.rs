#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{Daemon, TestEnv, run_with_stdin};
use serde_json::{Value, json};

const MOCK_CLAUDE: &str = r#"#!/bin/sh
state="$MOCK_STATE"
echo "$*" >> "$state/calls"
case "$*" in
  "plugin marketplace list --json")
    if [ -f "$state/marketplace" ]; then echo '[{"name":"disclaude","source":"github"}]'; else echo '[]'; fi ;;
  "plugin list --json")
    if [ -f "$state/plugin" ]; then echo '[{"id":"disclaude@disclaude","enabled":true}]'; else echo '[]'; fi ;;
  "plugin marketplace add "*)
    if [ -f "$state/fail-add" ]; then echo "repository not found" >&2; exit 1; fi
    touch "$state/marketplace" ;;
  "plugin install disclaude@disclaude") touch "$state/plugin" ;;
  "plugin uninstall disclaude@disclaude") rm -f "$state/plugin" ;;
  "plugin marketplace remove disclaude") rm -f "$state/marketplace" ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

const MOCK_SYSTEMCTL: &str = r#"#!/bin/sh
echo "$*" >> "$MOCK_STATE/systemctl"
exit 0
"#;

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

struct Mock {
    state: PathBuf,
}

impl Mock {
    fn new(env: &TestEnv) -> Self {
        let state = env.root().join("mock");
        std::fs::create_dir_all(&state).unwrap();
        Self { state }
    }

    fn calls(&self, file: &str) -> Vec<String> {
        std::fs::read_to_string(self.state.join(file))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .filter(|l| !l.ends_with("--json"))
            .collect()
    }
}

fn run(env: &TestEnv, mock: &Mock, args: &[&str]) -> String {
    let claude = script(env.root(), "claude-mock", MOCK_CLAUDE);
    let output = env
        .command()
        .args(args)
        .env("DISCLAUDE_CLAUDE_BIN", claude)
        .env("MOCK_STATE", &mock.state)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{args:?} failed:\n{text}");
    text
}

const SETTINGS: &str = "{\n    \"model\": \"opus\",\n    \"env\": {\"X\": \"1\"}\n}";

#[test]
fn setup_and_uninstall_are_idempotent_and_never_touch_settings_without_statusline() {
    let env = TestEnv::new();
    let mock = Mock::new(&env);
    let settings = env.claude_dir().join("settings.json");
    std::fs::write(&settings, SETTINGS).unwrap();

    run(&env, &mock, &["setup", "--no-autostart"]);
    let second = run(&env, &mock, &["setup", "--no-autostart"]);
    assert!(second.contains("already installed"), "{second}");
    assert_eq!(
        mock.calls("calls"),
        [
            "plugin marketplace add XSaitoKung2X/disclaude",
            "plugin install disclaude@disclaude"
        ]
    );
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), SETTINGS);
    let config: Value =
        serde_json::from_str(&std::fs::read_to_string(env.paths().config_file()).unwrap()).unwrap();
    assert_eq!(config["claude"]["configDir"], json!(env.claude_dir()));
    assert_eq!(config["server"]["port"], 0);
    let daemon = Daemon::attach(env.paths());
    assert_eq!(daemon.snapshot()["sessionCount"], 0);

    run(&env, &mock, &["uninstall"]);
    assert!(!disclaude::daemon::instance::is_running(&env.paths()));
    run(&env, &mock, &["uninstall"]);
    assert_eq!(
        mock.calls("calls")[2..],
        [
            "plugin uninstall disclaude@disclaude",
            "plugin marketplace remove disclaude"
        ]
    );
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), SETTINGS);
}

#[test]
fn statusline_round_trip_passes_the_old_statusline_through() {
    let env = TestEnv::new();
    let mock = Mock::new(&env);
    let settings = env.claude_dir().join("settings.json");
    let original = json!({
        "statusLine": { "type": "command", "command": "read x; echo \"old:$HOME\"", "padding": 3 },
        "theme": "dark"
    });
    std::fs::write(&settings, serde_json::to_string_pretty(&original).unwrap()).unwrap();

    run(&env, &mock, &["setup", "--no-autostart", "--statusline"]);
    run(&env, &mock, &["setup", "--no-autostart", "--statusline"]);
    let installed: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    let command = installed["statusLine"]["command"].as_str().unwrap().to_string();
    assert!(command.ends_with(" statusline"), "{command}");
    assert_eq!(installed["theme"], "dark");

    let daemon = Daemon::attach(env.paths());
    let payload = json!({
        "session_id": "sl",
        "cwd": "/secret/project",
        "workspace": { "current_dir": "/secret/project" },
        "model": { "id": "claude-opus-5-5", "display_name": "Opus 5.5" },
        "context_window": { "used_percentage": 12 },
        "rate_limits": { "five_hour": { "used_percentage": 40, "resets_at": 1999999999 } }
    });
    let output = run_with_stdin(env.command().arg("statusline"), &payload.to_string());
    let line = String::from_utf8_lossy(&output.stdout).to_string();
    assert_eq!(line.trim(), format!("old:{}", env.home().display()));
    let snapshot = daemon.wait_for("limits", |s| s["limits"]["fiveHour"]["used_percentage"] == 40.0);
    assert!(!snapshot.to_string().contains("secret"));

    run(&env, &mock, &["uninstall"]);
    let restored: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(restored, original);
    assert_eq!(
        restored.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["statusLine", "theme"]
    );
}

#[test]
fn statusline_without_a_previous_one_prints_its_own_line() {
    let env = TestEnv::new();
    let mock = Mock::new(&env);
    run(
        &env,
        &mock,
        &["setup", "--no-autostart", "--no-plugin", "--statusline"],
    );
    let _daemon = Daemon::attach(env.paths());
    let payload = json!({ "session_id": "x", "model": { "display_name": "Opus 5.5" }, "context_window": { "used_percentage": 7 } });
    let output = run_with_stdin(env.command().arg("statusline"), &payload.to_string());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Opus 5.5 · ctx 7%"));
    run(&env, &mock, &["uninstall", "--keep-plugin"]);
    assert!(!env.claude_dir().join("settings.json").exists());
}

fn run_interactive(env: &TestEnv, mock: &Mock, args: &[&str], answers: &str) -> String {
    let claude = script(env.root(), "claude-mock", MOCK_CLAUDE);
    let output = run_with_stdin(
        env.command()
            .args(args)
            .env("DISCLAUDE_CLAUDE_BIN", claude)
            .env("MOCK_STATE", &mock.state)
            .env("DISCLAUDE_ASSUME_TTY", "1"),
        answers,
    );
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    assert!(
        output.status.success(),
        "{args:?} failed:\n{text}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    text
}

#[cfg(target_os = "linux")]
#[test]
fn setup_adds_the_app_entry_and_asks_for_autostart_and_session_names_once() {
    let env = TestEnv::new();
    let mock = Mock::new(&env);
    let autostart = env.home().join(".config/autostart/disclaude.desktop");
    let app = env.home().join(".local/share/applications/disclaude.desktop");
    let icon = env
        .home()
        .join(".local/share/icons/hicolor/512x512/apps/disclaude.png");

    let output = run_interactive(&env, &mock, &["setup", "--no-plugin"], "y\nn\n");
    assert_eq!(output.matches("[y/N]").count(), 2, "{output}");
    let text = std::fs::read_to_string(&autostart).unwrap();
    assert!(text.contains("\" start"), "{text}");
    assert!(std::fs::read_to_string(&app).unwrap().contains("\" app"));
    assert!(std::fs::read(&icon).unwrap().starts_with(b"\x89PNG"));
    let config: Value =
        serde_json::from_str(&std::fs::read_to_string(env.paths().config_file()).unwrap()).unwrap();
    assert_eq!(config["presence"]["sessionNames"], "off");
    Daemon::attach(env.paths());

    let output = run_interactive(&env, &mock, &["setup", "--no-plugin"], "");
    assert!(
        !output.contains("[y/N]"),
        "a second setup must not ask again:\n{output}"
    );
    assert!(autostart.exists());

    let output = env.command().args(["autostart", "off"]).output().unwrap();
    assert!(output.status.success());
    assert!(!autostart.exists());
    run_interactive(&env, &mock, &["setup", "--no-plugin", "--session-names"], "");
    assert!(!autostart.exists(), "an answered question stays answered");
    let config: Value =
        serde_json::from_str(&std::fs::read_to_string(env.paths().config_file()).unwrap()).unwrap();
    assert_eq!(config["presence"]["sessionNames"], "title+project");

    run(&env, &mock, &["uninstall", "--keep-plugin"]);
    assert!(!app.exists() && !icon.exists() && !autostart.exists());
    assert!(!disclaude::daemon::instance::is_running(&env.paths()));
}

#[cfg(target_os = "linux")]
#[test]
fn setup_without_a_terminal_does_not_ask_and_leaves_autostart_off() {
    let env = TestEnv::new();
    let mock = Mock::new(&env);
    let output = run(&env, &mock, &["setup", "--no-plugin"]);
    assert!(!output.contains("[y/N]"), "{output}");
    assert!(output.contains("does not start at login"), "{output}");
    assert!(!env.home().join(".config/autostart/disclaude.desktop").exists());
    run(&env, &mock, &["uninstall", "--keep-plugin"]);
}

#[cfg(target_os = "linux")]
#[test]
fn setup_removes_the_old_systemd_service_in_every_state() {
    for (case, (user_unit, wants_link, package_unit)) in [
        (true, true, false),
        (false, true, false),
        (false, true, true),
        (false, false, false),
    ]
    .into_iter()
    .enumerate()
    {
        let env = TestEnv::new();
        let mock = Mock::new(&env);
        let systemctl = script(env.root(), "systemctl-mock", MOCK_SYSTEMCTL);
        let user = env.home().join(".config/systemd/user");
        let wants = user.join("default.target.wants/disclaude.service");
        let unit = user.join("disclaude.service");
        let package = env.root().join("package/disclaude.service");
        std::fs::create_dir_all(wants.parent().unwrap()).unwrap();
        if user_unit {
            std::fs::write(&unit, "[Service]\nExecStart=/old/disclaude daemon\n").unwrap();
        }
        if package_unit {
            std::fs::create_dir_all(package.parent().unwrap()).unwrap();
            std::fs::write(&package, "[Service]\n").unwrap();
        }
        if wants_link {
            let target = if user_unit { unit.clone() } else { package.clone() };
            std::os::unix::fs::symlink(&target, &wants).unwrap();
        }
        let claude = script(env.root(), "claude-mock", MOCK_CLAUDE);
        let output = env
            .command()
            .args(["setup", "--no-plugin", "--no-autostart"])
            .env("DISCLAUDE_CLAUDE_BIN", claude)
            .env("DISCLAUDE_SYSTEMCTL", &systemctl)
            .env("DISCLAUDE_PACKAGE_UNIT", &package)
            .env("MOCK_STATE", &mock.state)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "case {case}: {text}");
        assert!(unit.symlink_metadata().is_err(), "case {case}: unit left: {text}");
        assert!(
            wants.symlink_metadata().is_err(),
            "case {case}: link left: {text}"
        );
        let calls = mock.calls("systemctl");
        let migrated = user_unit || wants_link || package_unit;
        assert_eq!(
            calls.contains(&"--user disable --now disclaude.service".to_string()),
            migrated,
            "case {case}: {calls:?}"
        );
        Daemon::attach(env.paths());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn doctor_reports_a_dead_autostart_path_and_setup_repairs_it() {
    let env = TestEnv::new();
    let mock = Mock::new(&env);
    run(&env, &mock, &["setup", "--no-plugin", "--autostart"]);
    let desktop = env.home().join(".config/autostart/disclaude.desktop");
    let text = std::fs::read_to_string(&desktop).unwrap();
    assert!(text.contains("Exec=\""), "{text}");

    std::fs::write(&desktop, text.replace("Exec=\"", "Exec=\"/gone")).unwrap();
    let output = env.command().arg("doctor").output().unwrap();
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success());
    assert!(report.contains("no longer exists"), "{report}");

    run(&env, &mock, &["setup", "--no-plugin"]);
    assert!(!std::fs::read_to_string(&desktop).unwrap().contains("/gone"));
    run(&env, &mock, &["uninstall", "--keep-plugin"]);
    assert!(!desktop.exists());
}

#[test]
fn quit_keeps_disclaude_closed_until_it_is_started_again() {
    let env = TestEnv::new();
    let start = env.command().arg("start").output().unwrap();
    assert!(
        start.status.success(),
        "{}",
        String::from_utf8_lossy(&start.stderr)
    );
    let daemon = Daemon::attach(env.paths());

    let quit = env.command().arg("quit").output().unwrap();
    assert!(quit.status.success(), "{}", String::from_utf8_lossy(&quit.stderr));
    assert!(daemon.wait_exit(Duration::from_secs(5)));
    assert!(env.paths().quit_requested());

    env.hook(&common::hook_payload("UserPromptSubmit", "q"));
    run_with_stdin(env.command().arg("statusline"), r#"{"session_id":"q"}"#);
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !disclaude::daemon::instance::is_running(&env.paths()),
        "hooks must not start a closed disclaude"
    );
    let lines = doctor_lines(&env, "closed by the user");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("  ok"), "{lines:?}");

    assert!(env.command().arg("start").output().unwrap().status.success());
    assert!(!env.paths().quit_requested());
    let daemon = Daemon::attach(env.paths());
    env.hook(&common::hook_payload("UserPromptSubmit", "q"));
    daemon.wait_for("session after start", |s| s["sessionCount"] == 1);
}

#[test]
fn setup_explains_the_local_marketplace_when_the_repository_is_unreachable() {
    let env = TestEnv::new();
    let mock = Mock::new(&env);
    std::fs::write(mock.state.join("fail-add"), "").unwrap();
    let output = run(&env, &mock, &["setup", "--no-autostart"]);
    assert!(output.contains("repository not found"), "{output}");
    assert!(
        output.contains("--marketplace <root of the disclaude checkout>"),
        "{output}"
    );

    std::fs::remove_file(mock.state.join("fail-add")).unwrap();
    let checkout = env.root().join("checkout");
    run(
        &env,
        &mock,
        &[
            "setup",
            "--no-autostart",
            "--marketplace",
            checkout.to_str().unwrap(),
        ],
    );
    assert!(
        mock.calls("calls")
            .contains(&format!("plugin marketplace add {}", checkout.display()))
    );
    run(&env, &mock, &["uninstall"]);
}

fn doctor_lines(env: &TestEnv, needle: &str) -> Vec<String> {
    let output = env.command().arg("doctor").output().unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| l.contains(needle))
        .map(str::to_string)
        .collect()
}

#[test]
fn doctor_reports_discord_problems_once() {
    let env = TestEnv::new();
    let mut daemon = env.start_daemon();
    daemon.wait_for("client-id warning", |s| {
        s["warnings"].to_string().contains("clientId")
    });
    let lines = doctor_lines(&env, "clientId");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("  fail"), "{lines:?}");
    daemon.shutdown();

    env.write_config(&json!({ "discord": { "clientId": "123456789012345678" } }));
    let mut daemon = env.start_daemon();
    daemon.wait_for("unreachable warning", |s| {
        s["warnings"].to_string().contains("not reachable")
    });
    let lines = doctor_lines(&env, "Discord");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("no Discord socket found in"), "{lines:?}");
    assert!(lines[0].contains("no-discord"), "{lines:?}");
    daemon.shutdown();
}

#[test]
fn doctor_shows_the_daemon_error_once_when_a_socket_exists_but_discord_fails() {
    let env = TestEnv::new();
    env.write_config(&json!({ "discord": { "clientId": "123456789012345678" } }));
    let dir = env.root().join("no-discord");
    std::fs::create_dir_all(&dir).unwrap();
    let listener = std::os::unix::net::UnixListener::bind(dir.join("discord-ipc-0")).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            drop(stream);
        }
    });
    let mut daemon = env.start_daemon();
    daemon.wait_for("unreachable warning", |s| {
        s["warnings"].to_string().contains("not reachable")
    });
    let lines = doctor_lines(&env, "Discord");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("Discord is not reachable"), "{lines:?}");
    assert!(!lines[0].contains("no Discord socket found"), "{lines:?}");
    daemon.shutdown();
}

#[test]
fn a_daemon_started_directly_after_quit_still_gets_events() {
    let env = TestEnv::new();
    env.paths().mark_quit().unwrap();
    let daemon = env.start_daemon();
    assert!(
        !env.paths().quit_requested(),
        "a running daemon means disclaude is open"
    );
    env.hook(&common::hook_payload("UserPromptSubmit", "d"));
    daemon.wait_for("session from hook", |s| s["sessionCount"] == 1);
}
