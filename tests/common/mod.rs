#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use disclaude::core::http_client::{self, Response};
use disclaude::core::paths::Paths;
use disclaude::daemon::instance::{DaemonInfo, read_token};

pub const BIN: &str = env!("CARGO_BIN_EXE_disclaude");

pub struct TestEnv {
    pub dir: tempfile::TempDir,
}

impl TestEnv {
    pub fn new() -> Self {
        let env = Self {
            dir: tempfile::tempdir().expect("tempdir"),
        };
        std::fs::create_dir_all(env.claude_dir().join("projects")).unwrap();
        std::fs::create_dir_all(env.home()).unwrap();
        env.write_config(&serde_json::json!({ "server": { "port": 0 } }));
        env
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn home(&self) -> PathBuf {
        self.root().join("home")
    }

    pub fn claude_dir(&self) -> PathBuf {
        self.root().join("claude")
    }

    pub fn paths(&self) -> Paths {
        Paths {
            config_dir: self.root().join("config"),
            state_dir: self.root().join("state"),
        }
    }

    pub fn write_config(&self, value: &serde_json::Value) {
        let path = self.paths().config_file();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, serde_json::to_string_pretty(value).unwrap()).unwrap();
    }

    pub fn command(&self) -> Command {
        let mut cmd = Command::new(BIN);
        let paths = self.paths();
        cmd.env("DISCLAUDE_CONFIG_DIR", &paths.config_dir)
            .env("DISCLAUDE_STATE_DIR", &paths.state_dir)
            .env("CLAUDE_CONFIG_DIR", self.claude_dir())
            .env("DISCLAUDE_DISCORD_IPC_DIR", self.root().join("no-discord"))
            .env(
                "DISCLAUDE_DISCORD_PIPE_PREFIX",
                format!("disclaude-test-none-{}", std::process::id()),
            )
            .env("DISCLAUDE_CLAUDE_BIN", self.root().join("no-claude-cli"))
            .env("DISCLAUDE_SYSTEMCTL", self.root().join("no-systemctl"))
            .env("DISCLAUDE_PACKAGE_UNIT", self.root().join("no-package-unit"))
            .env(
                "DISCLAUDE_PACKAGE_DESKTOP",
                self.root().join("no-package-desktop"),
            )
            .env("HOME", self.home())
            .env("XDG_CONFIG_HOME", self.home().join(".config"))
            .env("XDG_STATE_HOME", self.home().join(".local/state"))
            .env("XDG_DATA_HOME", self.home().join(".local/share"))
            .env("USERPROFILE", self.home())
            .env("DISCLAUDE_LOG", "warn");
        cmd
    }

    pub fn start_daemon(&self) -> Daemon {
        let child = self
            .command()
            .arg("daemon")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn daemon");
        let daemon = Daemon {
            child: Some(child),
            paths: self.paths(),
        };
        daemon.wait_ready();
        daemon
    }

    pub fn hook(&self, payload: &serde_json::Value) -> std::process::Output {
        run_with_stdin(self.command().arg("hook"), &payload.to_string())
    }
}

/// Runs a command with piped stdio and fails with the command line instead of hanging when the
/// process does not end or a process it started keeps its output pipes open (inherited handles).
pub fn run_with_stdin(cmd: &mut Command, input: &str) -> std::process::Output {
    use std::io::{Read, Write};
    let what = format!("{cmd:?}");
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let read = |mut pipe: Box<dyn Read + Send>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let _ = pipe.read_to_end(&mut out);
            let _ = tx.send(out);
        });
        rx
    };
    let stdout = read(Box::new(child.stdout.take().unwrap()));
    let stderr = read(Box::new(child.stderr.take().unwrap()));
    let deadline = Instant::now() + COMMAND_TIMEOUT;
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait") {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("{what} did not exit within {COMMAND_TIMEOUT:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let collect = |rx: std::sync::mpsc::Receiver<Vec<u8>>, name: &str| {
        rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| {
            panic!("{what} exited, but its {name} stayed open: a process it started inherited the pipe")
        })
    };
    std::process::Output {
        status,
        stdout: collect(stdout, "stdout"),
        stderr: collect(stderr, "stderr"),
    }
}

pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

/// `Command::output` with the timeout and the pipe check of `run_with_stdin`.
pub trait Finish {
    fn finish(&mut self) -> std::process::Output;
}

impl Finish for Command {
    fn finish(&mut self) -> std::process::Output {
        run_with_stdin(self, "")
    }
}

pub struct Daemon {
    child: Option<Child>,
    pub paths: Paths,
}

impl Daemon {
    pub fn attach(paths: Paths) -> Self {
        let daemon = Self { child: None, paths };
        daemon.wait_ready();
        daemon
    }

    pub fn wait_ready(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let (Ok(info), Ok(_)) = (DaemonInfo::read(&self.paths), read_token(&self.paths))
                && http_client::request(info.port, "GET", "/", None, None, Duration::from_millis(500)).is_ok()
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("daemon did not become ready");
    }

    pub fn port(&self) -> u16 {
        DaemonInfo::read(&self.paths).unwrap().port
    }

    pub fn token(&self) -> String {
        read_token(&self.paths).unwrap()
    }

    pub fn get(&self, path: &str) -> Response {
        http_client::request(
            self.port(),
            "GET",
            path,
            Some(&self.token()),
            None,
            Duration::from_secs(2),
        )
        .unwrap()
    }

    pub fn post(&self, path: &str, body: &str) -> Response {
        http_client::request(
            self.port(),
            "POST",
            path,
            Some(&self.token()),
            Some(body),
            Duration::from_secs(2),
        )
        .unwrap()
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let response = self.get("/v1/status");
        assert_eq!(response.status, 200, "{}", response.body);
        serde_json::from_str::<serde_json::Value>(&response.body).unwrap()["snapshot"].clone()
    }

    pub fn wait_for(
        &self,
        what: &str,
        mut check: impl FnMut(&serde_json::Value) -> bool,
    ) -> serde_json::Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let snapshot = self.snapshot();
            if check(&snapshot) {
                return snapshot;
            }
            if Instant::now() > deadline {
                panic!("timed out waiting for {what}: {snapshot:#}");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[allow(dead_code)]
    pub fn wait_exit(&self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < deadline {
            if !disclaude::daemon::instance::is_running(&self.paths) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    pub fn shutdown(&mut self) {
        if let Ok(info) = DaemonInfo::read(&self.paths)
            && let Ok(token) = read_token(&self.paths)
        {
            let _ = http_client::request(
                info.port,
                "POST",
                "/v1/shutdown",
                Some(&token),
                Some("{}"),
                Duration::from_secs(1),
            );
        }
        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if child.try_wait().ok().flatten().is_some() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        } else {
            let deadline = Instant::now() + Duration::from_secs(5);
            while disclaude::daemon::instance::is_running(&self.paths) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn hook_payload(event: &str, session: &str) -> serde_json::Value {
    serde_json::json!({ "hook_event_name": event, "session_id": session })
}

pub fn raw_request(port: u16, request: &str) -> (u16, String) {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut out = String::new();
    let _ = stream.read_to_string(&mut out);
    let status = out
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, out)
}
