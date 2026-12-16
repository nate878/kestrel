//! `kestrel node start` (network D2): one devnet node, until it must stop.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Subcommand;
use commonware_runtime::{Runner as _, tokio};
use kestrel_node::config::Devnet;

#[derive(Subcommand)]
pub enum Command {
    /// Start node <INDEX> of the devnet in <DIR>.
    #[command(after_help = "Example:\n  kestrel node start ./devnet 0")]
    Start {
        /// The devnet's directory, as `kestrel devnet init` wrote it.
        dir: PathBuf,
        /// Which node, from 0.
        index: usize,
    },
}

pub fn run(command: Command) -> ExitCode {
    match command {
        Command::Start { dir, index } => start(dir, index),
    }
}

fn start(dir: PathBuf, index: usize) -> ExitCode {
    if let Err(refused) = kestrel_node::limits::raise_nofile() {
        crate::output::err(&format!("node {index} cannot start: {refused}"));
        return ExitCode::FAILURE;
    }
    let node = match Devnet::load(&dir, crate::output::devnet()).and_then(|d| d.node(&dir, index)) {
        Ok(node) => node,
        Err(e) => {
            crate::output::err(&format!("node {index} cannot start: {e}"));
            return ExitCode::FAILURE;
        }
    };
    let config = tokio::Config::new().with_storage_directory(&node.data);
    crate::output::out(&format!("node {index}: starting"));
    let stop = tokio::Runner::new(config).start(|context| async move {
        kestrel_node::run::run(context, node, move |height| {
            crate::output::out(&format!("node {index}: committed height {height}"));
        })
        .await
    });
    crate::output::err(&format!("node {index} stopped: {stop}"));
    ExitCode::FAILURE
}
