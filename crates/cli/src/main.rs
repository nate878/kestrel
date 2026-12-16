//! The `kestrel` command-line tool.

mod devnet;
mod devnet_cmd;
mod flood;
mod load;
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
    /// Create and load a local devnet (test keys only).
    #[command(subcommand)]
    Devnet(devnet_cmd::Command),
    /// Run a node (on Windows, under WSL2).
    #[command(subcommand)]
    Node(node::Command),
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Devnet(command) => devnet_cmd::run(command),
        Command::Node(command) => node::run(command),
    }
}
