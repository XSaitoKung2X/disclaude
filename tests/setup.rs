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
case "$*" in
  "--user restart disclaude.service")
    "$MOCK_DISCLAUDE" daemon </dev/null >/dev/null 2>&1 &
    ;;
  "--user disable --now disclaude.service")
    "$MOCK_DISCLAUDE" status >/dev/null 2>&1 && kill "$(sed -n 's/.*"pid": *\([0-9]*\).*/\1/p' "$DISCLAUDE_STATE_DIR/daemon.json")"
    ;;
esac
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

#[cfg(target_os = "linux")]
#[test]
fn linux_autostart_writes_a_user_unit_or_uses_the_packaged_one() {
    let env = TestEnv::new();
    let mock = Mock::new(&env);
    let systemctl = script(env.root(), "systemctl-mock", MOCK_SYSTEMCTL);
    let unit = env.home().join(".config/systemd/user/disclaude.service");
    let package_unit = env.root().join("package/disclaude.service");
    let with_systemd = |args: &[&str]| {
        let output = env
            .command()
            .args(args)
            .env("DISCLAUDE_SYSTEMCTL", &systemctl)
            .env("DISCLAUDE_PACKAGE_UNIT", &package_unit)
            .env("MOCK_STATE", &mock.state)
            .env("MOCK_DISCLAUDE", common::BIN)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout).to_string();
        assert!(
            output.status.success(),
            "{text}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        text
    };

    with_systemd(&["setup", "--no-plugin"]);
    let text = std::fs::read_to_string(&unit).unwrap();
    assert!(text.contains(&format!(
        "ExecStart=\"{}\" daemon",
        std::fs::canonicalize(common::BIN).unwrap().display()
    )));
    assert!(
        mock.calls("systemctl")
            .contains(&"--user enable disclaude.service".to_string())
    );
    Daemon::attach(env.paths());

    std::fs::create_dir_all(package_unit.parent().unwrap()).unwrap();
    std::fs::write(&package_unit, "[Service]\nExecStart=/usr/bin/disclaude daemon\n").unwrap();
    let output = with_systemd(&["setup", "--no-plugin"]);
    assert!(!unit.exists(), "{output}");

    std::fs::remove_file(&package_unit).unwrap();
    with_systemd(&["setup", "--no-plugin"]);
    with_systemd(&["uninstall", "--keep-plugin"]);
    assert!(!unit.exists());
    assert!(
        mock.calls("systemctl")
            .contains(&"--user disable --now disclaude.service".to_string())
    );
    std::thread::sleep(Duration::from_millis(100));
    assert!(!disclaude::daemon::instance::is_running(&env.paths()));
}

#[cfg(target_os = "linux")]
#[test]
fn linux_without_systemd_falls_back_to_xdg_autostart_and_doctor_reports_dead_paths() {
    let env = TestEnv::new();
    let mock = Mock::new(&env);
    run(&env, &mock, &["setup", "--no-plugin"]);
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
