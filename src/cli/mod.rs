mod app;
mod daemon;
mod dashboard;
mod doctor;
pub mod format;
pub mod hook;
pub mod status;
mod statusline;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::core::paths::Paths;

#[derive(Parser)]
#[command(name = "disclaude", version, about = "Discord Rich Presence for Claude Code")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Start disclaude and open the dashboard (what the app menu entry runs)
    App,
    /// Start disclaude in the background (what autostart runs at login)
    Start,
    /// Close disclaude. Claude Code events do not start it again until you open the app.
    Quit,
    /// Turn starting at login on or off
    Autostart {
        #[command(subcommand)]
        action: app::AutostartAction,
    },
    /// Run the background daemon in the foreground
    Daemon,
    /// Forward a Claude Code hook event from stdin to the daemon (used by the plugin)
    Hook,
    /// Forward statusline data to the daemon and print a status line (used by setup --statusline)
    Statusline,
    /// Show what the daemon currently sees
    Status {
        /// Print the raw JSON snapshot
        #[arg(long)]
        json: bool,
    },
    /// Check the installation and explain problems
    Doctor,
    /// Open the local dashboard in the browser
    Dashboard {
        /// Print the one-time link instead of opening a browser
        #[arg(long)]
        print: bool,
    },
    /// Install the Claude Code plugin and autostart
    Setup(crate::setup::SetupArgs),
    /// Remove everything that setup installed
    Uninstall(crate::setup::UninstallArgs),
    /// Print the JSON schema of config.json
    Schema,
}

pub fn run() -> ExitCode {
    let cli = Cli::parse();
    let paths = match Paths::resolve() {
        Ok(paths) => paths,
        Err(e) => {
            if matches!(cli.command, Command::Hook | Command::Statusline) {
                return ExitCode::SUCCESS;
            }
            eprintln!("error: {e:#}");
            return ExitCode::FAILURE;
        }
    };
    let result = match cli.command {
        Command::Hook => return hook::run(&paths),
        Command::Statusline => return statusline::run(&paths),
        Command::Daemon => return daemon::run(paths),
        Command::App => app::app(&paths),
        Command::Start => app::start(&paths),
        Command::Quit => app::quit(&paths),
        Command::Autostart { action } => app::autostart(action),
        Command::Status { json } => status::run(&paths, json),
        Command::Doctor => return doctor::run(&paths),
        Command::Dashboard { print } => dashboard::run(&paths, print),
        Command::Setup(args) => crate::setup::setup(&paths, &args),
        Command::Uninstall(args) => crate::setup::uninstall(&paths, &args),
        Command::Schema => {
            println!(
                "{}",
                serde_json::to_string_pretty(&crate::core::config::Config::json_schema()).unwrap_or_default()
            );
            Ok(())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Entry point of `disclaudew.exe`, the Windows launcher without a console window.
/// `app` opens the app, `start` (autostart) and no argument run the daemon after undoing a quit.
pub fn run_launcher() -> ExitCode {
    let Ok(paths) = Paths::resolve() else {
        return ExitCode::FAILURE;
    };
    match std::env::args().nth(1).as_deref() {
        Some("app") => match app::app(&paths) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        Some("daemon") => daemon::run(paths),
        _ => {
            paths.clear_quit();
            daemon::run(paths)
        }
    }
}
