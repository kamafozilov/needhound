use anyhow::Result;
use clap::Parser;

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
compile_error!("NeedHound runs on Linux and macOS");

mod discover;
mod github;
mod launcher;
mod local;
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
    action: Option<launcher::Action>,
}

fn main() -> Result<()> {
    launcher::run(
        Cli::parse()
            .action
            .unwrap_or(launcher::Action::Start { no_open: false }),
    )
}
