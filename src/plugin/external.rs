use std::future::Future;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::core::config::ExternalPluginConfig;
use crate::core::snapshot::Snapshot;
use crate::plugin::protocol::{self, PROTOCOL_VERSION};
use crate::plugin::{Plugin, PluginContext};

pub const QUEUE_SIZE: usize = 256;
pub const MAX_LINE: usize = 64 * 1024;
pub const MAX_RESTARTS: u32 = 3;
const INIT_TIMEOUT: Duration = Duration::from_secs(5);
const HANG_AFTER: Duration = Duration::from_secs(30);
const STDERR_BURST: u32 = 20;
const STABLE_RUN: Duration = Duration::from_secs(60);
const STDERR_WINDOW: Duration = Duration::from_secs(10);

pub struct ExternalPlugin {
    config: ExternalPluginConfig,
}

impl ExternalPlugin {
    pub fn new(config: ExternalPluginConfig) -> Self {
        Self { config }
    }
}

impl Plugin for ExternalPlugin {
    fn name(&self) -> &str {
        &self.config.name
    }

    fn run(self: Box<Self>, ctx: PluginContext) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(host(self.config, ctx))
    }
}

enum Outcome {
    Shutdown,
    Failed(String),
}

fn init_timeout() -> Duration {
    std::env::var("DISCLAUDE_PLUGIN_INIT_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or(INIT_TIMEOUT)
}

fn hang_after() -> Duration {
    std::env::var("DISCLAUDE_PLUGIN_HANG_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or(HANG_AFTER)
}

async fn host(config: ExternalPluginConfig, ctx: PluginContext) {
    let mut shutdown = ctx.shutdown();
    let mut failures = 0u32;
    loop {
        let started = Instant::now();
        match run_once(&config, &ctx).await {
            Outcome::Shutdown => break,
            Outcome::Failed(reason) => {
                if started.elapsed() >= STABLE_RUN {
                    failures = 0;
                }
                failures += 1;
                tracing::warn!("plugin {} stopped: {reason}", config.name);
                if failures > MAX_RESTARTS {
                    ctx.set_warning(
                        "failed",
                        Some(format!(
                            "Plugin {} stopped after {MAX_RESTARTS} restarts: {reason}",
                            config.name
                        )),
                    );
                    break;
                }
                let delay = Duration::from_millis(250 << (failures - 1));
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = shutdown.changed() => break,
                }
            }
        }
    }
}

async fn run_once(config: &ExternalPluginConfig, ctx: &PluginContext) -> Outcome {
    let mut child = match Command::new(&config.command)
        .args(&config.args)
        .env("DISCLAUDE_PLUGIN_PROTOCOL", PROTOCOL_VERSION.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(e) => return Outcome::Failed(format!("cannot start `{}`: {e}", config.command)),
    };
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Outcome::Failed("missing stdio".into());
    };
    let (tx, mut rx) = mpsc::channel::<String>(QUEUE_SIZE);
    let writer = tokio::spawn(async move {
        let mut stdin = stdin;
        while let Some(mut line) = rx.recv().await {
            line.push('\n');
            if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                break;
            }
        }
    });
    let name = config.name.clone();
    let logger = tokio::spawn(log_stderr(name, stderr));
    let outcome = converse(config, ctx, &mut child, &tx, BufReader::new(stdout)).await;
    if matches!(outcome, Outcome::Shutdown) {
        let _ = tokio::time::timeout(Duration::from_secs(1), child.wait()).await;
    }
    let _ = child.kill().await;
    writer.abort();
    logger.abort();
    outcome
}

async fn converse(
    config: &ExternalPluginConfig,
    ctx: &PluginContext,
    child: &mut Child,
    tx: &mpsc::Sender<String>,
    mut stdout: BufReader<tokio::process::ChildStdout>,
) -> Outcome {
    let mut snapshots = ctx.snapshots();
    let mut shutdown = ctx.shutdown();
    let init = protocol::request(
        1,
        "initialize",
        json!({
            "protocolVersion": PROTOCOL_VERSION,
            "daemonVersion": crate::VERSION,
            "name": config.name,
            "config": config.config,
        }),
    );
    let _ = tx.try_send(init.to_string());
    let init_deadline = Instant::now() + init_timeout();
    let mut initialized = false;
    let mut previous: Option<Snapshot> = None;
    let mut dropping_since: Option<Instant> = None;
    let mut lines = LineReader::default();

    loop {
        let init_timer = tokio::time::sleep_until(init_deadline);
        tokio::select! {
            line = lines.next_line(&mut stdout) => {
                let line = match line {
                    Ok(Some(line)) => line,
                    Ok(None) => return Outcome::Failed("closed its output".into()),
                    Err(e) => return Outcome::Failed(e.to_string()),
                };
                let Ok(message) = serde_json::from_str::<Value>(&line) else {
                    tracing::debug!("plugin {} sent a line that is not JSON", config.name);
                    continue;
                };
                if message.get("method").is_none() {
                    if message["id"] == 1 && !initialized {
                        initialized = true;
                        ctx.set_warning("failed", None);
                        let snapshot = protocol::sanitized(&snapshots.borrow_and_update());
                        if !send_all(tx, protocol::changes(None, &snapshot), &mut dropping_since) {
                            return Outcome::Failed("not reading its input".into());
                        }
                        previous = Some(snapshot);
                    }
                    continue;
                }
                if let Some(reply) = handle_request(&message, &snapshots.borrow()) {
                    let _ = tx.try_send(reply.to_string());
                }
            }
            _ = init_timer, if !initialized => {
                return Outcome::Failed("did not answer initialize in time".into());
            }
            changed = snapshots.changed(), if initialized => {
                if changed.is_err() {
                    return Outcome::Shutdown;
                }
                let snapshot = protocol::sanitized(&snapshots.borrow_and_update());
                let notifications = protocol::changes(previous.as_ref(), &snapshot);
                previous = Some(snapshot);
                if !send_all(tx, notifications, &mut dropping_since) {
                    return Outcome::Failed("not reading its input".into());
                }
            }
            status = child.wait() => {
                return Outcome::Failed(match status {
                    Ok(status) => format!("exited ({status})"),
                    Err(e) => e.to_string(),
                });
            }
            _ = shutdown.changed() => {
                let _ = tx.try_send(protocol::notification("shutdown", json!({})).to_string());
                return Outcome::Shutdown;
            }
        }
    }
}

fn send_all(tx: &mpsc::Sender<String>, messages: Vec<Value>, dropping_since: &mut Option<Instant>) -> bool {
    for message in messages {
        match tx.try_send(message.to_string()) {
            Ok(()) => *dropping_since = None,
            Err(mpsc::error::TrySendError::Full(_)) => {
                let since = *dropping_since.get_or_insert_with(|| {
                    tracing::warn!("a plugin does not keep up, dropping notifications");
                    Instant::now()
                });
                if since.elapsed() >= hang_after() {
                    return false;
                }
            }
            Err(mpsc::error::TrySendError::Closed(_)) => return false,
        }
    }
    true
}

fn handle_request(message: &Value, snapshot: &Arc<Snapshot>) -> Option<Value> {
    let id = message.get("id")?;
    Some(match message["method"].as_str() {
        Some("state.snapshot") => protocol::result(id, json!(protocol::sanitized(snapshot))),
        Some("ping") => protocol::result(id, json!({})),
        _ => protocol::error(id, -32601, "method not found"),
    })
}

#[derive(Default)]
pub struct LineReader {
    buf: Vec<u8>,
    oversized: bool,
}

impl LineReader {
    pub async fn next_line<R: AsyncBufRead + Unpin>(
        &mut self,
        reader: &mut R,
    ) -> std::io::Result<Option<String>> {
        loop {
            let available = reader.fill_buf().await?;
            if available.is_empty() {
                return Ok(None);
            }
            let (chunk, done) = match available.iter().position(|b| *b == b'\n') {
                Some(pos) => (&available[..pos], Some(pos + 1)),
                None => (available, None),
            };
            if !self.oversized && self.buf.len() + chunk.len() <= MAX_LINE {
                self.buf.extend_from_slice(chunk);
            } else {
                self.oversized = true;
                self.buf.clear();
            }
            let consumed = done.unwrap_or(available.len());
            reader.consume(consumed);
            if done.is_none() {
                continue;
            }
            if std::mem::take(&mut self.oversized) {
                tracing::warn!("dropped a plugin message larger than {MAX_LINE} bytes");
                continue;
            }
            let line = String::from_utf8_lossy(&self.buf).into_owned();
            self.buf.clear();
            return Ok(Some(line));
        }
    }
}

async fn log_stderr(name: String, stderr: tokio::process::ChildStderr) {
    let mut reader = BufReader::new(stderr);
    let mut lines = LineReader::default();
    let mut window_start = Instant::now();
    let mut count = 0u32;
    while let Ok(Some(line)) = lines.next_line(&mut reader).await {
        if window_start.elapsed() > STDERR_WINDOW {
            window_start = Instant::now();
            count = 0;
        }
        count += 1;
        if count <= STDERR_BURST {
            let line: String = line.chars().take(500).collect();
            tracing::info!("[plugin {name}] {line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn drops_oversized_lines_and_keeps_reading() {
        let big = "x".repeat(MAX_LINE + 10);
        let input = format!("{big}\nsmall\n");
        let mut reader = BufReader::new(input.as_bytes());
        let mut lines = LineReader::default();
        assert_eq!(
            lines.next_line(&mut reader).await.unwrap().as_deref(),
            Some("small")
        );
        assert_eq!(lines.next_line(&mut reader).await.unwrap(), None);
    }
}
