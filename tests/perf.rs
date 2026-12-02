//! Performance checks for criteria 6 and 11. Run with a release build:
//! `cargo test --release --test perf -- --ignored --test-threads=1`

mod common;

use std::io::Write;
use std::net::TcpListener;
use std::time::{Duration, Instant, SystemTime};

use common::{Daemon, TestEnv, hook_payload};
use disclaude::daemon::instance::{DaemonInfo, InstanceLock, is_running};

const RUNS: usize = 20;

fn median(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    samples[samples.len() / 2]
}

fn limit(linux_ms: u64, other_ms: u64) -> Duration {
    Duration::from_millis(if cfg!(target_os = "linux") {
        linux_ms
    } else {
        other_ms
    })
}

fn timed_hook(env: &TestEnv) -> Duration {
    let started = Instant::now();
    let output = env.hook(&hook_payload("UserPromptSubmit", "perf"));
    let elapsed = started.elapsed();
    assert!(output.status.success());
    elapsed
}

#[test]
#[ignore = "performance, run in the perf CI job"]
fn hook_is_fast_without_a_daemon_including_the_detached_start() {
    let env = TestEnv::new();
    let mut samples = Vec::new();
    for _ in 0..RUNS {
        samples.push(timed_hook(&env));
        let mut daemon = Daemon::attach(env.paths());
        daemon.shutdown();
        assert!(!is_running(&env.paths()));
    }
    let median = median(samples);
    println!("hook without daemon: median {median:?}");
    if cfg!(target_os = "linux") {
        assert!(median < limit(50, 200), "median {median:?}");
    }
}

#[test]
#[ignore = "performance, run in the perf CI job"]
fn hook_gives_up_quickly_on_a_hanging_daemon() {
    let env = TestEnv::new();
    let paths = env.paths();
    let _lock = InstanceLock::acquire(&paths).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming().flatten() {
            held.push(stream);
        }
    });
    DaemonInfo::new(port).write(&paths).unwrap();
    std::fs::write(paths.token_file(), "a".repeat(64)).unwrap();
    let samples: Vec<Duration> = (0..RUNS).map(|_| timed_hook(&env)).collect();
    let worst = *samples.iter().max().unwrap();
    println!(
        "hook against a hanging daemon: median {:?}, worst {worst:?}",
        median(samples.clone())
    );
    if cfg!(target_os = "linux") {
        assert!(worst < Duration::from_millis(400), "worst {worst:?}");
    }
}

fn assistant_line(i: usize) -> String {
    let ts = chrono::Utc::now().to_rfc3339();
    let pad = "x".repeat(2000);
    format!(
        r#"{{"type":"assistant","requestId":"r{i}","timestamp":"{ts}","message":{{"id":"m{i}","model":"claude-opus-5-5","content":[{{"type":"text","text":"{pad}"}}],"usage":{{"input_tokens":1,"output_tokens":1,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}}}}"#
    )
}

#[cfg(target_os = "linux")]
fn peak_rss_kb(pid: u32) -> u64 {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    status
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| v.parse().ok())
        .unwrap()
}

#[test]
#[ignore = "performance, run in the perf CI job"]
fn starts_fast_with_two_gigabytes_of_old_transcripts() {
    let env = TestEnv::new();
    let projects = env.claude_dir().join("projects");
    let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
    for i in 0..20 {
        let dir = projects.join(format!("-old-project-{i}"));
        std::fs::create_dir_all(&dir).unwrap();
        let file = std::fs::File::create(dir.join(format!("{i:08}-old.jsonl"))).unwrap();
        file.set_len(100 * 1024 * 1024).unwrap();
        file.set_modified(old).unwrap();
    }
    let today = projects.join("-today");
    std::fs::create_dir_all(&today).unwrap();
    let mut file = std::io::BufWriter::new(std::fs::File::create(today.join("today.jsonl")).unwrap());
    let lines = 10_000;
    for i in 0..lines {
        writeln!(file, "{}", assistant_line(i)).unwrap();
    }
    file.flush().unwrap();
    drop(file);

    let started = Instant::now();
    let daemon = env.start_daemon();
    let ready = started.elapsed();
    daemon.wait_for("today's tokens", |s| {
        s["tokensToday"]["total"] == 2 * lines as u64
    });
    println!(
        "ready after {ready:?}, tokens counted after {:?}",
        started.elapsed()
    );
    assert!(ready < Duration::from_secs(1), "ready after {ready:?}");
    #[cfg(target_os = "linux")]
    {
        let pid = serde_json::from_str::<serde_json::Value>(&daemon.get("/v1/status").body).unwrap()["pid"]
            .as_u64()
            .unwrap() as u32;
        let rss = peak_rss_kb(pid);
        println!("peak RSS {rss} kB");
        assert!(rss < 50 * 1024, "peak RSS {rss} kB");
    }
}
