mod common;

use std::time::{Duration, Instant};

use common::{TestEnv, hook_payload};
use serde_json::json;

fn today_ts() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[test]
fn hook_events_drive_the_session_state() {
    let env = TestEnv::new();
    let daemon = env.start_daemon();

    env.hook(&hook_payload("UserPromptSubmit", "sess-1"));
    daemon.wait_for("thinking", |s| s["activity"] == "thinking");

    let mut pre = hook_payload("PreToolUse", "sess-1");
    pre["tool_name"] = json!("Edit");
    pre["tool_use_id"] = json!("toolu_1");
    env.hook(&pre);
    daemon.wait_for("coding", |s| s["activity"] == "coding");

    let mut post = hook_payload("PostToolUse", "sess-1");
    post["tool_name"] = json!("Edit");
    post["tool_use_id"] = json!("toolu_1");
    env.hook(&post);
    env.hook(&hook_payload("Stop", "sess-1"));
    let snap = daemon.wait_for("waiting for reply", |s| s["activity"] == "waitingReply");
    assert_eq!(snap["sessionCount"], 1);
    assert_eq!(snap["sessions"][0]["id"], "sess-1");

    env.hook(&hook_payload("SessionEnd", "sess-1"));
    daemon.wait_for("session removed", |s| {
        s["sessionCount"] == 0 && s["activity"].is_null()
    });
}

#[test]
fn hook_content_never_reaches_the_daemon_logs_or_api() {
    let env = TestEnv::new();
    let daemon = {
        let child = env
            .command()
            .env("DISCLAUDE_LOG", "trace")
            .arg("daemon")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::mem::forget(child);
        common::Daemon::attach(env.paths())
    };
    let payload = json!({
        "hook_event_name": "PreToolUse",
        "session_id": "sess-secret",
        "cwd": "/home/alice/top-secret-project",
        "prompt": "PROMPT-CANARY",
        "tool_name": "Bash",
        "tool_use_id": "toolu_9",
        "tool_input": { "command": "echo INPUT-CANARY" },
        "tool_response": { "stdout": "OUTPUT-CANARY" },
        "transcript_path": env.claude_dir().join("projects/top-secret-project/sess-secret.jsonl"),
    });
    env.hook(&payload);
    daemon.wait_for("running", |s| s["activity"] == "running");
    let status = daemon.get("/v1/status").body;
    std::thread::sleep(Duration::from_millis(200));
    let log = std::fs::read_to_string(env.paths().log_file()).unwrap_or_default();
    for canary in [
        "PROMPT-CANARY",
        "INPUT-CANARY",
        "OUTPUT-CANARY",
        "top-secret-project",
        "transcript",
    ] {
        assert!(!status.contains(canary), "{canary} in status: {status}");
        assert!(!log.contains(canary), "{canary} in log: {log}");
    }
}

#[test]
fn transcripts_provide_tokens_model_and_activity() {
    let env = TestEnv::new();
    let slug = env.claude_dir().join("projects/-home-u-proj");
    std::fs::create_dir_all(slug.join("sess-t/subagents")).unwrap();
    let ts = today_ts();
    let line = |id: &str, req: &str, model: &str, output: u64| {
        format!(
            r#"{{"type":"assistant","requestId":"{req}","timestamp":"{ts}","message":{{"id":"{id}","model":"{model}","usage":{{"input_tokens":10,"output_tokens":{output},"cache_creation_input_tokens":100,"cache_read_input_tokens":1000}}}}}}"#
        )
    };
    std::fs::write(
        slug.join("sess-t.jsonl"),
        [
            line("m1", "r1", "claude-opus-5-5", 5),
            line("m1", "r1", "claude-opus-5-5", 50),
            "{broken".to_string(),
            line("m2", "r2", "claude-opus-5-5", 20),
            String::new(),
        ]
        .join("\n"),
    )
    .unwrap();
    std::fs::write(
        slug.join("sess-t/subagents/agent-1.jsonl"),
        format!("{}\n", line("m3", "r3", "claude-haiku-5-5", 30)),
    )
    .unwrap();

    let daemon = env.start_daemon();
    let snap = daemon.wait_for("tokens", |s| s["tokensToday"]["total"] != 0);
    assert_eq!(snap["tokensToday"]["input"], 30);
    assert_eq!(snap["tokensToday"]["output"], 100);
    assert_eq!(snap["tokensToday"]["cacheCreation"], 300);
    assert_eq!(snap["tokensToday"]["cacheRead"], 3000);
    assert_eq!(snap["tokensToday"]["total"], 3430);
    assert_eq!(snap["model"], "Opus 5.5");
    assert_eq!(snap["sessionCount"], 1);

    let mut event = hook_payload("UserPromptSubmit", "sess-t");
    event["transcript_path"] = json!(slug.join("sess-t.jsonl"));
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(slug.join("sess-t.jsonl"))
        .unwrap();
    writeln!(file, "{}", line("m4", "r4", "claude-opus-5-5", 1)).unwrap();
    env.hook(&event);
    daemon.wait_for("hinted transcript read", |s| s["tokensToday"]["output"] == 101);
}

#[test]
fn second_daemon_exits_with_already_running() {
    let env = TestEnv::new();
    let _daemon = env.start_daemon();
    let output = env.command().arg("daemon").output().unwrap();
    assert_eq!(output.status.code(), Some(3), "{output:?}");
}

#[test]
fn hook_starts_one_detached_daemon_and_returns_immediately() {
    let env = TestEnv::new();
    let started = Instant::now();
    let handles: Vec<_> = (0..10)
        .map(|_| {
            let mut cmd = env.command();
            std::thread::spawn(move || {
                common::run_with_stdin(
                    cmd.arg("hook"),
                    &hook_payload("SessionStart", "sess-x").to_string(),
                )
            })
        })
        .collect();
    for handle in handles {
        let output = handle.join().unwrap();
        assert!(output.status.success());
        assert!(output.stdout.is_empty());
    }
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "hooks waited for the daemon"
    );
    let mut daemon = common::Daemon::attach(env.paths());
    let pid = disclaude::daemon::instance::DaemonInfo::read(&env.paths())
        .unwrap()
        .pid;
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        disclaude::daemon::instance::DaemonInfo::read(&env.paths())
            .unwrap()
            .pid,
        pid
    );
    assert!(disclaude::daemon::instance::is_running(&env.paths()));
    env.hook(&hook_payload("UserPromptSubmit", "sess-x"));
    daemon.wait_for("event after autostart", |s| s["activity"] == "thinking");
    daemon.shutdown();
}

#[test]
fn hook_gives_up_quickly_when_the_daemon_hangs() {
    let env = TestEnv::new();
    let paths = env.paths();
    std::fs::create_dir_all(&paths.state_dir).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming().flatten() {
            held.push(stream);
        }
    });
    disclaude::daemon::instance::DaemonInfo {
        port,
        pid: 1,
        version: "x".into(),
    }
    .write(&paths)
    .unwrap();
    std::fs::write(paths.token_file(), "a".repeat(64)).unwrap();
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(paths.lock_file())
        .unwrap();
    lock.try_lock().unwrap();

    let started = Instant::now();
    let output = env.hook(&hook_payload("Stop", "s"));
    let elapsed = started.elapsed();
    assert!(output.status.success());
    assert!(elapsed < Duration::from_millis(1500), "took {elapsed:?}");
    drop(lock);
}

#[test]
fn hook_ignores_garbage_input() {
    let env = TestEnv::new();
    let output = common::run_with_stdin(env.command().arg("hook"), "not json");
    assert!(output.status.success());
    assert!(!disclaude::daemon::instance::is_running(&env.paths()));
}

#[test]
fn hook_never_sends_the_token_to_a_stale_daemon_port() {
    let env = TestEnv::new();
    let paths = env.paths();
    std::fs::create_dir_all(&paths.state_dir).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    disclaude::daemon::instance::DaemonInfo {
        port,
        pid: 1,
        version: "x".into(),
    }
    .write(&paths)
    .unwrap();
    std::fs::write(paths.token_file(), "b".repeat(64)).unwrap();

    let output = env.hook(&hook_payload("Stop", "s"));
    assert!(output.status.success());
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        listener.accept().is_err(),
        "the hook connected to a port without a running daemon"
    );
    let mut daemon = common::Daemon::attach(env.paths());
    daemon.shutdown();
}

#[test]
fn resumed_session_shows_up_again() {
    let env = TestEnv::new();
    let daemon = env.start_daemon();
    env.hook(&hook_payload("SessionStart", "resume-me"));
    env.hook(&hook_payload("SessionEnd", "resume-me"));
    daemon.wait_for("ended", |s| s["sessionCount"] == 0);
    std::thread::sleep(Duration::from_millis(20));
    env.hook(&hook_payload("SessionStart", "resume-me"));
    env.hook(&hook_payload("UserPromptSubmit", "resume-me"));
    daemon.wait_for("resumed", |s| {
        s["sessionCount"] == 1 && s["activity"] == "thinking"
    });
}

#[test]
fn session_names_come_from_the_transcript_and_stay_out_of_the_log() {
    let env = TestEnv::new();
    let slug = env.claude_dir().join("projects/-work-billing");
    std::fs::create_dir_all(&slug).unwrap();
    let ts = today_ts();
    std::fs::write(
        slug.join("sess-n.jsonl"),
        format!(
            "{}\n{}\n",
            r#"{"type":"custom-title","customTitle":"TITLE\u202eCANARY","sessionId":"sess-n"}"#,
            format_args!(
                r#"{{"type":"assistant","timestamp":"{ts}","cwd":"/work/billing-canary","gitBranch":"feat/x","message":{{"id":"m1","model":"claude-opus-5-5"}}}}"#
            )
        ),
    )
    .unwrap();
    let daemon = {
        let child = env
            .command()
            .env("DISCLAUDE_LOG", "trace")
            .arg("daemon")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::mem::forget(child);
        common::Daemon::attach(env.paths())
    };
    let snap = daemon.wait_for("names", |s| s["sessions"][0]["names"]["title"].is_string());
    let names = &snap["sessions"][0]["names"];
    assert_eq!(names["title"], "TITLECANARY");
    assert_eq!(names["project"], "billing-canary");
    assert_eq!(names["branch"], "feat/x");
    std::thread::sleep(Duration::from_millis(200));
    let log = std::fs::read_to_string(env.paths().log_file()).unwrap_or_default();
    assert!(!log.contains("CANARY"), "{log}");
    assert!(!log.contains("billing"), "{log}");
}
