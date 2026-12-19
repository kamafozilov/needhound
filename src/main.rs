use std::fs;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use needhound::{Record, demo};
use rusqlite::{Connection, OpenFlags};

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod agent;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod discover;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod github;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod launcher;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod local;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod public;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod summary;
mod web;

const DIRECTORY: &str = ".needhound-demo";
const CONFIG: &str = ".needhound-demo/config.toml";
const DATABASE: &str = ".needhound-demo/library.sqlite3";

#[derive(Parser)]
#[command(
    version,
    about = "Open your offline library in the background (Linux and macOS) or run a command"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[command(flatten)]
    Desktop(launcher::Action),
    /// Collect approved Discover topics while this command stays open
    #[cfg(target_os = "linux")]
    RunSchedules {
        /// Run approved project schedules instead of Discover
        #[arg(long)]
        projects: bool,
    },
    /// Serve the desktop app on this computer
    #[command(group(clap::ArgGroup::new("source").required(true).args(["library", "sample", "project", "github", "results", "discover", "draft"])))]
    Serve {
        /// Browse personal ideas and manage decisions offline (Linux and macOS)
        #[arg(long)]
        library: bool,
        /// Load the fictional example in the local application library
        #[arg(long)]
        sample: bool,
        /// Find public reports without a project (Linux only)
        #[arg(long)]
        discover: bool,
        /// Review one absolute project folder in your browser (Linux only)
        #[arg(long)]
        project: Option<std::path::PathBuf>,
        /// Review one public GitHub repository without signing in (Linux only)
        #[arg(long, value_name = "OWNER/REPO")]
        github: Option<String>,
        /// Open recorded results for a project ID offline (Linux only)
        #[arg(long, value_name = "PROJECT_ID[:REFERENCE]")]
        results: Option<String>,
        /// Review one pending project summary offline (Linux only)
        #[arg(long, value_name = "PROJECT_ID")]
        draft: Option<String>,
    },
    /// Run the stdio MCP bridge for a local review
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Mcp {
        channel: u64,
        /// Offer a return tool. Saving a result still requires separate browser approval.
        #[arg(long)]
        report: bool,
        /// Use the separate Discover review, never a project connection.
        #[arg(long, conflicts_with = "report")]
        discover: bool,
        /// Read one existing idea. Adding a note requires separate approval.
        #[arg(long, conflicts_with_all = ["report", "discover"])]
        evidence: bool,
    },
    /// Wait for browser approval and print the reviewed JSON once
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Context { channel: u64 },
    /// Print one stored result after browser approval
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Result { channel: u64 },
    /// Print one approved idea snapshot once
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Idea { channel: u64 },
    /// Create an isolated library in the current directory
    Init {
        /// Use synthetic issues, alternative documentation and model replies
        #[arg(long, required = true)]
        demo: bool,
    },
    /// Collect demo issues and analyze the saved reports
    Scan,
    /// Show stored ideas and their evidence offline
    Ideas,
}

fn main() -> Result<()> {
    let Some(command) = Cli::parse().command else {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return launcher::run(launcher::Action::Start { no_open: false });
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        anyhow::bail!("Background launch requires Linux or macOS. See needhound --help.");
    };
    if matches!(
        command,
        Command::Init { .. } | Command::Scan | Command::Ideas
    ) {
        println!("Offline demo: all reports, links and model replies are fictional.");
    }
    match command {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Command::Desktop(action) => launcher::run(action)?,
        #[cfg(target_os = "linux")]
        Command::RunSchedules { projects } => web::runner::run(projects)?,
        Command::Serve {
            library,
            project,
            github,
            results,
            draft,
            discover,
            ..
        } => web::serve(
            project.as_deref(),
            github.as_deref(),
            results.as_deref(),
            draft.as_deref(),
            discover,
            library,
        )?,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Command::Mcp {
            channel,
            report,
            discover,
            evidence,
        } => agent::run(
            channel,
            if evidence {
                agent::Recipient::Evidence
            } else if discover {
                agent::Recipient::Discover
            } else if report {
                agent::Recipient::Report
            } else {
                agent::Recipient::Codex
            },
        )?,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Command::Context { channel } => agent::run(channel, agent::Recipient::Cli)?,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Command::Result { channel } => agent::run(channel, agent::Recipient::Result)?,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Command::Idea { channel } => agent::run(channel, agent::Recipient::Idea)?,
        Command::Init { .. } => {
            fs::create_dir(DIRECTORY).with_context(|| {
                format!("Cannot create {DIRECTORY}. If it exists, run needhound scan or use a clean directory")
            })?;
            demo::initialize(&Connection::open(DATABASE)?)?;
            fs::write(CONFIG, "mode = \"demo\"\n")?;
            println!("Created {CONFIG} and {DATABASE}. Run needhound scan.");
        }
        Command::Scan => {
            let config = fs::read_to_string(CONFIG).context(
                "Cannot read demo settings. Run needhound init --demo in a clean directory",
            )?;
            let settings: toml::Table = toml::from_str(&config)?;
            ensure!(
                settings.get("mode").and_then(toml::Value::as_str) == Some("demo"),
                "Only mode = \"demo\" is supported in {CONFIG}"
            );
            let mut db = open_library(OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            let result = demo::scan(&mut db)?;
            println!(
                "Demo GitHub issues: {} new, {} updated. Model calls: {}. Ideas: {}.",
                result.new, result.updated, result.model_calls, result.outcome
            );
        }
        Command::Ideas => {
            let db = open_library(OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let ideas = demo::ideas(&db)?;
            if ideas.is_empty() {
                println!("No stored ideas. Run needhound scan.");
            }
            for idea in ideas {
                println!("\n{}", idea.summary.title);
                println!("Observed: {}", idea.summary.observation);
                println!("Proposal: {}", idea.summary.proposal);
                println!("\nReports:");
                for report in idea.reports {
                    print_record(&report);
                }
                println!("\nClosest alternative:");
                print_record(&idea.alternative);
                println!("Remaining gap: {}", idea.summary.gap);
            }
        }
    }
    Ok(())
}

fn open_library(flags: OpenFlags) -> Result<Connection> {
    Connection::open_with_flags(DATABASE, flags).with_context(|| {
        format!("Cannot open {DATABASE}. Run needhound init --demo in a clean directory")
    })
}

fn print_record(record: &Record) {
    println!("  {}: {}\n  {}", record.id, record.text, record.url);
}
