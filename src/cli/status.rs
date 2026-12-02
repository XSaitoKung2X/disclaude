use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::cli::format::snapshot_lines;
use crate::core::http_client;
use crate::core::paths::Paths;
use crate::core::snapshot::Snapshot;
use crate::daemon::instance::{DaemonInfo, read_token};

#[derive(serde::Deserialize)]
pub struct StatusResponse {
    pub pid: u32,
    pub port: u16,
    pub version: String,
    pub snapshot: Snapshot,
}

pub fn fetch(paths: &Paths) -> Result<StatusResponse> {
    let info = DaemonInfo::read(paths)?;
    let token = read_token(paths)?;
    let response = http_client::request(
        info.port,
        "GET",
        "/v1/status",
        Some(&token),
        None,
        Duration::from_secs(2),
    )
    .context("the daemon does not answer")?;
    if response.status != 200 {
        bail!("the daemon answered with status {}", response.status);
    }
    Ok(serde_json::from_str(&response.body)?)
}

pub fn run(paths: &Paths, json: bool) -> Result<()> {
    let status =
        fetch(paths).context("disclaude daemon is not running (start it with `disclaude daemon`)")?;
    if json {
        println!("{}", serde_json::to_string_pretty(&status.snapshot)?);
        return Ok(());
    }
    println!(
        "disclaude {} · daemon on 127.0.0.1:{} (pid {})",
        status.version, status.port, status.pid
    );
    for line in snapshot_lines(&status.snapshot) {
        println!("{line}");
    }
    Ok(())
}
