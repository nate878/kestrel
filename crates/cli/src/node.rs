//! `kestrel node start` (network D2, D5) and `kestrel node check` (D5): one devnet node, until
//! it must stop; and whether a public devnet's node can be reached.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Subcommand;
use commonware_runtime::{Runner as _, Spawner as _, Supervisor as _, tokio};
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
    /// Check node <INDEX>'s port mapping and its connections to the other nodes.
    #[command(after_help = "Example:\n  kestrel node check ./devnet 3")]
    Check {
        /// The devnet's directory, as `kestrel devnet init` wrote it.
        dir: PathBuf,
        /// Which node, from 0.
        index: usize,
    },
}

pub fn run(command: Command) -> ExitCode {
    match command {
        Command::Start { dir, index } => start(dir, index),
        Command::Check { dir, index } => crate::node_check::check(&dir, index),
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
    // A public devnet's node maps its ports while it runs (D5).
    let ports = node
        .consensus
        .public
        .then(|| [node.consensus.listen.port(), node.ingress.listen.port()]);
    let config = tokio::Config::new().with_storage_directory(&node.data);
    crate::output::out(&format!("node {index}: starting"));
    let stop = tokio::Runner::new(config).start(|context| async move {
        let (stopped, held) = futures::channel::oneshot::channel();
        let holder = ports.map(|ports| {
            context
                .child("portmap")
                .spawn(move |context| crate::node_map::hold(context, index, ports, held))
        });
        let stop = kestrel_node::run::run(context, node, move |height| {
            crate::output::out(&format!("node {index}: committed height {height}"));
        })
        .await;
        // A clean stop removes the leases (D5).
        let _ = stopped.send(());
        if let Some(holder) = holder {
            let _ = holder.await;
        }
        stop
    });
    crate::output::err(&format!("node {index} stopped: {stop}"));
    ExitCode::FAILURE
}
