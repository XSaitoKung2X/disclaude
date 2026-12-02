pub mod claude;
pub mod cli;
pub mod core;
pub mod daemon;
pub mod discord;
pub mod plugin;
pub mod server;
pub mod setup;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
