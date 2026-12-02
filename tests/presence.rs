mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{TestEnv, hook_payload};
use disclaude::discord::ipc::{OP_FRAME, OP_HANDSHAKE, read_frame, write_frame};
use serde_json::{Value, json};

#[derive(Default)]
struct Recorded {
    handshakes: Vec<Value>,
    activities: Vec<(Instant, Value)>,
}

struct FakeDiscord {
    recorded: Arc<Mutex<Recorded>>,
    runtime: tokio::runtime::Runtime,
    task: Option<tokio::task::JoinHandle<()>>,
    endpoint: String,
}

async fn serve_connection<S>(mut stream: S, recorded: Arc<Mutex<Recorded>>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let Ok((op, hello)) = read_frame(&mut stream).await else {
        return;
    };
    assert_eq!(op, OP_HANDSHAKE);
    recorded.lock().unwrap().handshakes.push(hello);
    write_frame(
        &mut stream,
        OP_FRAME,
        &json!({ "cmd": "DISPATCH", "evt": "READY", "data": { "v": 1 } }),
    )
    .await
    .unwrap();
    while let Ok((_, frame)) = read_frame(&mut stream).await {
        recorded
            .lock()
            .unwrap()
            .activities
            .push((Instant::now(), frame["args"]["activity"].clone()));
        let reply = json!({ "cmd": "SET_ACTIVITY", "nonce": frame["nonce"], "evt": null, "data": {} });
        if write_frame(&mut stream, OP_FRAME, &reply).await.is_err() {
            break;
        }
    }
}

impl FakeDiscord {
    fn start(env: &TestEnv) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let endpoint = if cfg!(windows) {
            format!(r"\\.\pipe\{}0", pipe_prefix(env))
        } else {
            env.root().join("ipc").join("discord-ipc-0").display().to_string()
        };
        let mut fake = Self {
            recorded: Arc::default(),
            runtime,
            task: None,
            endpoint,
        };
        fake.listen();
        fake
    }

    fn listen(&mut self) {
        let recorded = self.recorded.clone();
        let endpoint = self.endpoint.clone();
        self.task = Some(self.runtime.spawn(async move {
            #[cfg(unix)]
            {
                let path = std::path::PathBuf::from(&endpoint);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                let _ = std::fs::remove_file(&path);
                let listener = tokio::net::UnixListener::bind(&path).unwrap();
                loop {
                    let (stream, _) = listener.accept().await.unwrap();
                    tokio::spawn(serve_connection(stream, recorded.clone()));
                }
            }
            #[cfg(windows)]
            {
                use tokio::net::windows::named_pipe::ServerOptions;
                // No first_pipe_instance: after `stop` the daemon may still hold its end of the old
                // pipe for a moment, and the name is unique to this test anyway.
                let mut server = ServerOptions::new().create(&endpoint).unwrap();
                loop {
                    server.connect().await.unwrap();
                    let connected = server;
                    server = ServerOptions::new().create(&endpoint).unwrap();
                    tokio::spawn(serve_connection(connected, recorded.clone()));
                }
            }
        }));
    }

    fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        let old = std::mem::replace(
            &mut self.runtime,
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap(),
        );
        old.shutdown_timeout(Duration::from_secs(1));
    }

    fn activities(&self) -> Vec<(Instant, Value)> {
        self.recorded.lock().unwrap().activities.clone()
    }

    fn handshakes(&self) -> usize {
        self.recorded.lock().unwrap().handshakes.len()
    }

    fn wait_for(&self, what: &str, check: impl Fn(&[(Instant, Value)]) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if check(&self.activities()) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}: {:#?}",
                self.activities()
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

/// Tests in this file run in parallel in one process, so the pipe name also carries the name of the
/// test's temporary directory. Otherwise two fake Discords collide and daemons talk to the wrong one.
fn pipe_prefix(env: &TestEnv) -> String {
    format!(
        "disclaude-test-{}-{}-",
        std::process::id(),
        env.root().file_name().unwrap().to_string_lossy()
    )
}

fn start_daemon(env: &TestEnv) -> common::Daemon {
    let child = env
        .command()
        .env("DISCLAUDE_DISCORD_IPC_DIR", env.root().join("ipc"))
        .env("DISCLAUDE_DISCORD_PIPE_PREFIX", pipe_prefix(env))
        .env("DISCLAUDE_PRESENCE_MIN_INTERVAL_MS", "400")
        .env("DISCLAUDE_PRESENCE_CLEAR_GRACE_MS", "1000")
        .env("DISCLAUDE_PRESENCE_HEARTBEAT_MS", "500")
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::mem::forget(child);
    common::Daemon::attach(env.paths())
}

fn last_details(activities: &[(Instant, Value)]) -> Option<String> {
    activities
        .last()
        .and_then(|(_, a)| a["details"].as_str().map(str::to_string))
}

#[test]
fn presence_follows_activity_throttles_reconnects_and_clears() {
    let env = TestEnv::new();
    env.write_config(&json!({ "server": { "port": 0 }, "discord": { "clientId": "123456789" } }));
    let mut discord = FakeDiscord::start(&env);
    let daemon = start_daemon(&env);

    let started = Instant::now();
    env.hook(&hook_payload("UserPromptSubmit", "sess-d"));
    discord.wait_for("thinking", |a| last_details(a).as_deref() == Some("Thinking"));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(
        discord.recorded.lock().unwrap().handshakes[0]["client_id"],
        "123456789"
    );
    let first = discord.activities()[0].1.clone();
    assert_eq!(first["assets"]["large_image"], "mascot-thinking");
    assert!(first["timestamps"]["start"].as_u64().is_some());
    assert!(!first.to_string().contains("sess-d"));

    for (i, tool) in ["Read", "Edit", "Bash"].iter().enumerate() {
        let mut pre = hook_payload("PreToolUse", "sess-d");
        pre["tool_name"] = json!(tool);
        pre["tool_use_id"] = json!(format!("t{i}"));
        env.hook(&pre);
    }
    discord.wait_for("running", |a| {
        last_details(a).as_deref() == Some("Running commands")
    });
    let activities = discord.activities();
    for pair in activities.windows(2) {
        let gap = pair[1].0.duration_since(pair[0].0);
        assert!(gap >= Duration::from_millis(350), "updates {gap:?} apart");
    }

    let before = discord.handshakes();
    discord.stop();
    std::thread::sleep(Duration::from_millis(700));
    discord.listen();
    let deadline = Instant::now() + Duration::from_secs(15);
    while discord.handshakes() == before {
        assert!(Instant::now() < deadline, "daemon did not reconnect");
        std::thread::sleep(Duration::from_millis(50));
    }
    let count = discord.activities().len();
    discord.wait_for("activity restored after reconnect", |a| {
        a.len() > count && last_details(a).as_deref() == Some("Running commands")
    });

    env.hook(&hook_payload("SessionEnd", "sess-d"));
    discord.wait_for("cleared after grace", |a| {
        a.last().is_some_and(|(_, v)| v.is_null())
    });
    drop(daemon);
}

#[test]
fn missing_client_id_and_missing_discord_are_reported_not_fatal() {
    let env = TestEnv::new();
    let daemon = start_daemon(&env);
    daemon.wait_for("client id warning", |s| {
        s["warnings"]
            .as_array()
            .is_some_and(|w| w.iter().any(|w| w["code"] == "presence-client-id"))
    });
    env.write_config(&json!({ "server": { "port": 0 }, "discord": { "clientId": "42" } }));
    daemon.wait_for("unavailable warning", |s| {
        s["warnings"]
            .as_array()
            .is_some_and(|w| w.iter().any(|w| w["code"] == "presence-unavailable"))
    });
    env.hook(&hook_payload("UserPromptSubmit", "s"));
    daemon.wait_for("still tracking", |s| s["activity"] == "thinking");
}

#[test]
fn session_names_reach_discord_only_when_switched_on() {
    let env = TestEnv::new();
    env.write_config(&json!({ "server": { "port": 0 }, "discord": { "clientId": "123456789" } }));
    let slug = env.claude_dir().join("projects/-work-api");
    std::fs::create_dir_all(&slug).unwrap();
    std::fs::write(
        slug.join("sess-n.jsonl"),
        "{\"type\":\"custom-title\",\"customTitle\":\"Release prep\",\"sessionId\":\"sess-n\"}\n",
    )
    .unwrap();
    let discord = FakeDiscord::start(&env);
    let daemon = start_daemon(&env);
    env.hook(&hook_payload("UserPromptSubmit", "sess-n"));
    daemon.wait_for("names", |s| s["sessions"][0]["names"]["title"] == "Release prep");
    discord.wait_for("thinking", |a| last_details(a).as_deref() == Some("Thinking"));
    assert!(
        !discord
            .activities()
            .iter()
            .any(|(_, a)| a.to_string().contains("Release")),
        "names must stay out of Discord by default"
    );

    env.write_config(&json!({
        "server": { "port": 0 },
        "discord": { "clientId": "123456789" },
        "presence": { "sessionNames": "title+project" },
    }));
    discord.wait_for("named", |a| {
        last_details(a).as_deref() == Some("Thinking · Release prep")
    });
}
