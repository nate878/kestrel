//! The `kestrel` command-line tool.

mod devnet;
mod devnet_cmd;
mod flood;
mod load;
mod node;
mod output;
mod wallet;

use clap::{Parser, Subcommand};
use std::process::ExitCode;

/// Kestrel: a payments chain you can verify yourself.
#[derive(Parser)]
#[command(name = "kestrel", version, about)]
struct Cli {
    /// Print machine-readable JSON instead of text.
    #[arg(long, global = true)]
    json: bool,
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
    /// Create or restore your wallet.
    #[command(subcommand)]
    Wallet(wallet::Command),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Devnet(command) => devnet_cmd::run(command),
        Command::Node(command) => node::run(command),
        Command::Wallet(command) => wallet::run(command, cli.json),
    }
}
