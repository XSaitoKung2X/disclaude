use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::core::http_client;
use crate::core::paths::Paths;
use crate::daemon::instance::{DaemonInfo, read_token};

pub fn run(paths: &Paths, print: bool) -> Result<()> {
    let info = DaemonInfo::read(paths).context("disclaude daemon is not running")?;
    let token = read_token(paths)?;
    let response = http_client::request(
        info.port,
        "POST",
        "/v1/dashboard-code",
        Some(&token),
        Some("{}"),
        Duration::from_secs(2),
    )?;
    if response.status != 200 {
        bail!("the daemon answered with status {}", response.status);
    }
    let code: serde_json::Value = serde_json::from_str(&response.body)?;
    let code = code["code"].as_str().context("missing code")?;
    let url = format!("http://127.0.0.1:{}/auth?code={code}", info.port);
    if print || open_browser(&url).is_err() {
        println!("Open this link within 60 seconds: {url}");
    } else {
        println!("Opening the dashboard in your browser.");
    }
    Ok(())
}

fn open_browser(url: &str) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let mut command = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(url);
        c
    } else if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("browser launcher failed"))
    }
}
