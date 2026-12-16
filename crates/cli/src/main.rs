//! The `kestrel` command-line tool.

#[cfg(unix)]
mod node;

use clap::{Parser, Subcommand};
use std::process::ExitCode;

/// Kestrel: a payments chain you can verify yourself.
#[derive(Parser)]
#[command(name = "kestrel", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a node (Linux and macOS; on Windows, under WSL2).
    #[cfg(unix)]
    #[command(subcommand)]
    Node(node::Command),
}

fn main() -> ExitCode {
    match Cli::parse().command {
        #[cfg(unix)]
        Command::Node(command) => node::run(command),
    }
}
