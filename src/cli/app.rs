use std::time::Duration;

use anyhow::{Result, bail};
use clap::Subcommand;

use crate::cli::{dashboard, hook::spawn_detached_daemon, status};
use crate::core::http_client;
use crate::core::paths::Paths;
use crate::daemon::instance::{self, DaemonInfo, read_token};
use crate::setup::{autostart, current_exe, wait_until};

#[derive(Subcommand, Debug, Clone, Copy)]
pub enum AutostartAction {
    /// Start disclaude at login
    On,
    /// Do not start disclaude at login
    Off,
    /// Show whether disclaude starts at login
    Status,
}

/// Starts the daemon in the background (used at login). Undoes a quit.
pub fn start(paths: &Paths) -> Result<()> {
    paths.clear_quit();
    if !instance::is_running(paths) {
        spawn_detached_daemon()?;
    }
    if !wait_until(Duration::from_secs(5), || status::fetch(paths).is_ok()) {
        bail!("disclaude did not start, run `disclaude doctor`");
    }
    Ok(())
}

/// What the app menu entry runs: start disclaude and open the dashboard.
pub fn app(paths: &Paths) -> Result<()> {
    start(paths)?;
    dashboard::run(paths, false)
}

/// Closes disclaude. Hooks do not start it again until the app or autostart does.
pub fn quit(paths: &Paths) -> Result<()> {
    paths.mark_quit()?;
    if !instance::is_running(paths) {
        println!("disclaude is closed");
        return Ok(());
    }
    if let (Ok(info), Ok(token)) = (DaemonInfo::read(paths), read_token(paths)) {
        let _ = http_client::request(
            info.port,
            "POST",
            "/v1/quit",
            Some(&token),
            Some("{}"),
            Duration::from_secs(2),
        );
    }
    if !wait_until(Duration::from_secs(5), || !instance::is_running(paths)) {
        bail!("disclaude did not close within 5 seconds");
    }
    println!("disclaude is closed");
    Ok(())
}

pub fn autostart(action: AutostartAction) -> Result<()> {
    let done = match action {
        AutostartAction::On => autostart::install(&current_exe()?)?,
        AutostartAction::Off => autostart::uninstall()?,
        AutostartAction::Status => {
            match autostart::installed() {
                Some(installed) => println!("on: {}", installed.describe()),
                None => println!("off"),
            }
            return Ok(());
        }
    };
    if done.is_empty() {
        println!("nothing to change");
    }
    done.iter().for_each(|line| println!("{line}"));
    Ok(())
}
