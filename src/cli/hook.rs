use std::io::Read;
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use anyhow::{Context, Result};

use crate::claude::hook::filter_payload;
use crate::core::http_client;
use crate::core::paths::{Paths, default_claude_config_dir};
use crate::core::time::now_ms;
use crate::daemon::instance::{self, DaemonInfo, read_token};

pub const DELIVERY_TIMEOUT: Duration = Duration::from_millis(300);
const MAX_STDIN: u64 = 16 * 1024 * 1024;

pub fn run(paths: &Paths) -> ExitCode {
    let ts = now_ms();
    if let Ok(input) = read_stdin() {
        let _ = forward(paths, &input, ts);
    }
    ExitCode::SUCCESS
}

pub fn read_stdin() -> Result<Vec<u8>> {
    let mut input = Vec::new();
    std::io::stdin().take(MAX_STDIN).read_to_end(&mut input)?;
    Ok(input)
}

fn forward(paths: &Paths, input: &[u8], ts: u64) -> Result<()> {
    let raw: serde_json::Value = serde_json::from_slice(input)?;
    let config_dir = default_claude_config_dir().map(|p| p.display().to_string());
    let event = filter_payload(&raw, ts, config_dir).context("unexpected hook payload")?;
    deliver(paths, "/v1/events", &serde_json::to_string(&event)?);
    Ok(())
}

pub fn deliver(paths: &Paths, path: &str, body: &str) -> Option<String> {
    if !instance::is_running(paths) {
        if !paths.quit_requested() {
            let _ = spawn_detached_daemon();
        }
        return None;
    }
    let info = DaemonInfo::read(paths).ok()?;
    let token = read_token(paths).ok()?;
    http_client::request(
        info.port,
        "POST",
        path,
        Some(&token),
        Some(body),
        DELIVERY_TIMEOUT,
    )
    .ok()
    .filter(|r| r.status / 100 == 2)
    .map(|r| r.body)
}

pub fn spawn_detached_daemon() -> Result<()> {
    let exe = std::env::current_exe()?;
    let mut command = Command::new(exe);
    command
        .arg("daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        keep_std_handles_private();
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    command.spawn()?;
    Ok(())
}

/// Windows passes every inheritable handle to a child, and the standard handles of this process
/// are inheritable when its parent created them as pipes (Claude Code, tests). The daemon would
/// then hold those pipes open, and whoever reads them would wait for the daemon to exit. Clearing
/// the flag only affects children started from now on.
#[cfg(windows)]
fn keep_std_handles_private() {
    use std::os::windows::io::{AsRawHandle, RawHandle};
    const HANDLE_FLAG_INHERIT: u32 = 1;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetHandleInformation(handle: RawHandle, mask: u32, flags: u32) -> i32;
    }
    for handle in [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ] {
        if !handle.is_null() {
            // SAFETY: the handles belong to this process and stay open; failure is harmless.
            unsafe {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}
