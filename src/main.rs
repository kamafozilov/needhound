use anyhow::Result;
use clap::Parser;

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
compile_error!("NeedHound runs on Linux and macOS");

mod agent;
mod discover;
mod github;
mod launcher;
mod local;
mod loopback;
mod public;
mod summary;
mod web;

#[derive(Parser)]
#[command(
    version,
    about = "Open NeedHound in your browser. It runs in the background on this computer"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(clap::Subcommand)]
enum Command {
    #[command(flatten)]
    App(launcher::Action),
    /// Connect an agent such as Claude Code or Codex. The agent starts this, not you
    Mcp,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Some(Command::Mcp) => agent::run(),
        Some(Command::App(action)) => launcher::run(action),
        None => launcher::run(launcher::Action::Start { no_open: false }),
    }
}
