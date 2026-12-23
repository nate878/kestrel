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
    let loaded = Devnet::load(&dir, crate::output::devnet()).and_then(|d| {
        Ok((
            d.node(&dir, index)?,
            d.nodes.get(index).and_then(|n| n.host.clone()),
        ))
    });
    let (node, host) = match loaded {
        Ok(loaded) => loaded,
        Err(e) => {
            crate::output::err(&format!("node {index} cannot start: {e}"));
            return ExitCode::FAILURE;
        }
    };
    // A node at a public address maps its ports while it runs (D5); one at a loopback or local
    // address (a devnet on one network) maps nothing.
    let public = host
        .as_deref()
        .and_then(|h| h.parse::<std::net::Ipv4Addr>().ok())
        .is_some_and(|ip| kestrel_node::portmap::reach(ip) == kestrel_node::portmap::Reach::Public);
    let ports = public.then(|| [node.consensus.listen.port(), node.ingress.listen.port()]);
    let config = tokio::Config::new().with_storage_directory(&node.data);
    crate::output::out(&format!("node {index}: starting"));
    let moved = node.data.join(kestrel_node::config::MOVED);
    let stop = tokio::Runner::new(config).start(|context| async move {
        // Checked again now that the runtime holds the directory (CW `storage/hold.rs`): an
        // export that held it first has marked the node moved (network D6a).
        if std::fs::symlink_metadata(&moved).is_ok() {
            return kestrel_node::start::Stop::Genesis(format!(
                "node {index} was moved to another machine (kestrel devnet export)"
            ));
        }
        // The first height report comes once the networks are up: then the holder maps.
        let (running, ran) = futures::channel::oneshot::channel();
        let running = std::sync::Mutex::new(Some(running));
        if let Some(ports) = ports {
            context
                .child("portmap")
                .spawn(move |context| crate::node_map::hold(context, index, ports, ran));
        }
        kestrel_node::run::run(context, node, move |tip| {
            if let Some(running) = running.lock().ok().and_then(|mut r| r.take()) {
                let _ = running.send(());
            }
            crate::output::out(&format!("node {index}: committed height {}", tip.height));
        })
        .await
    });
    crate::output::err(&format!("node {index} stopped: {stop}"));
    ExitCode::FAILURE
}
