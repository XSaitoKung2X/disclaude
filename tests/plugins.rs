mod common;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::{TestEnv, hook_payload};
use serde_json::json;

fn fake_plugin() -> PathBuf {
    static BUILD: std::sync::Once = std::sync::Once::new();
    BUILD.call_once(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = std::process::Command::new(cargo)
            .args(["build", "--example", "fake_plugin"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("cargo build --example fake_plugin");
        assert!(status.success());
    });
    let mut path = PathBuf::from(common::BIN);
    path.pop();
    path.push("examples");
    path.push(format!("fake_plugin{}", std::env::consts::EXE_SUFFIX));
    assert!(path.exists(), "build examples first: {}", path.display());
    path
}

fn plugin_env(mode: &str) -> (TestEnv, PathBuf) {
    let env = TestEnv::new();
    let out = env.root().join(format!("{mode}.log"));
    env.write_config(&json!({
        "server": { "port": 0 },
        "plugins": [{
            "name": "fake",
            "command": fake_plugin(),
            "args": [mode, out],
            "config": { "greeting": "hi" }
        }]
    }));
    (env, out)
}

fn read_lines(path: &PathBuf) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

fn wait_until(what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !check() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn wait_for_line(out: &PathBuf, what: &str, check: impl Fn(&str) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !read_lines(out).iter().any(|l| check(l)) {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}, the plugin wrote:\n{}",
            read_lines(out).join("\n")
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn external_plugin_gets_initialize_events_and_snapshot() {
    let (env, out) = plugin_env("echo");
    let mut daemon = env.start_daemon();
    wait_until("initialize", || {
        read_lines(&out).iter().any(|l| l.contains("initialize"))
    });
    let init: serde_json::Value = serde_json::from_str(
        read_lines(&out)
            .iter()
            .find(|l| l.contains("initialize"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(init["params"]["config"]["greeting"], "hi");
    assert_eq!(init["params"]["protocolVersion"], 1);

    let mut pre = hook_payload("PreToolUse", "sess-p");
    pre["tool_name"] = json!("Bash");
    pre["tool_use_id"] = json!("t1");
    pre["cwd"] = json!("/home/u/PRIVATE-DIR");
    env.hook(&pre);
    wait_until("state.changed running", || {
        read_lines(&out)
            .iter()
            .any(|l| l.contains("state.changed") && l.contains("running"))
    });
    wait_until("snapshot reply", || {
        read_lines(&out).iter().any(|l| l.contains("\"id\":\"q1\""))
    });
    // The host sends these right after state.changed, but the plugin writes each line on its own,
    // so the file can lag behind the line the test waited for.
    wait_for_line(&out, "session.updated", |l| l.contains("session.updated"));
    wait_for_line(&out, "metrics.updated", |l| l.contains("metrics.updated"));
    daemon.shutdown();
    wait_until("shutdown notification", || {
        read_lines(&out).iter().any(|l| l.contains("\"shutdown\""))
    });
    let all = read_lines(&out).join("\n");
    assert!(!all.contains("PRIVATE-DIR"));
    assert!(!all.contains(&env.claude_dir().display().to_string()));
}

#[test]
fn crashing_plugin_is_restarted_three_times_and_daemon_keeps_running() {
    let (env, out) = plugin_env("crash");
    let daemon = env.start_daemon();
    wait_until("four starts", || {
        read_lines(&out).iter().filter(|l| *l == "start").count() == 4
    });
    daemon.wait_for("plugin failure warning", |s| {
        s["warnings"]
            .as_array()
            .is_some_and(|w| w.iter().any(|w| w["code"] == "fake-failed"))
    });
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(read_lines(&out).iter().filter(|l| *l == "start").count(), 4);
    env.hook(&hook_payload("UserPromptSubmit", "s"));
    daemon.wait_for("daemon still works", |s| s["activity"] == "thinking");
}

#[test]
fn plugin_that_stops_reading_does_not_block_the_daemon() {
    let (env, out) = plugin_env("noread");
    let child = env
        .command()
        .env("DISCLAUDE_PLUGIN_HANG_MS", "500")
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::mem::forget(child);
    let daemon = common::Daemon::attach(env.paths());
    wait_until("initialize", || {
        read_lines(&out).iter().any(|l| l.contains("initialize"))
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut i = 0u64;
    while read_lines(&out).iter().filter(|l| *l == "start").count() < 2 {
        assert!(Instant::now() < deadline, "plugin was never restarted");
        let event = json!({
            "event": if i.is_multiple_of(2) { "UserPromptSubmit" } else { "Stop" },
            "ts": disclaude::core::time::now_ms(),
            "version": disclaude::VERSION,
            "session_id": format!("session-{i}"),
        });
        let started = Instant::now();
        assert_eq!(daemon.post("/v1/events", &event.to_string()).status, 202);
        assert!(started.elapsed() < Duration::from_secs(1));
        std::thread::sleep(Duration::from_millis(3));
        i += 1;
    }
    env.hook(&hook_payload("UserPromptSubmit", "final"));
    daemon.wait_for("daemon responsive", |s| {
        s["sessions"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x["id"] == "final"))
    });
}

#[test]
fn plugin_that_never_initializes_is_restarted() {
    let (env, out) = plugin_env("hang");
    let child = env
        .command()
        .env("DISCLAUDE_PLUGIN_INIT_MS", "300")
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::mem::forget(child);
    let _daemon = common::Daemon::attach(env.paths());
    wait_until("restarts", || {
        read_lines(&out).iter().filter(|l| *l == "start").count() >= 2
    });
}
