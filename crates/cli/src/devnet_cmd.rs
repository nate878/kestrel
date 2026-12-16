//! `kestrel devnet init` and the hidden `kestrel devnet load` (network D1, D3).

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Subcommand;

#[derive(Subcommand)]
pub enum Command {
    /// Create a devnet of <VALIDATORS> nodes in <DIR>, a new directory.
    #[command(after_help = "Example:\n  kestrel devnet init ./devnet --validators 4")]
    Init {
        /// Where to create it; it must not exist.
        dir: PathBuf,
        /// How many validators: 4, 7, 10, 13, 16 or 19.
        #[arg(long)]
        validators: usize,
    },
    /// Send test transfers to the devnet in <DIR> until stopped.
    #[command(hide = true)]
    Load { dir: PathBuf },
    /// Flood every node's ingress channels from client <CLIENT> until stopped (CI only).
    #[command(hide = true)]
    Flood { dir: PathBuf, client: usize },
}

pub fn run(command: Command) -> ExitCode {
    match command {
        Command::Init { dir, validators } => match crate::devnet::init(&dir, validators) {
            Ok(devnet) => {
                println!(
                    "Created a devnet of {} validators in {}.",
                    devnet.nodes.len(),
                    dir.display()
                );
                println!(
                    "Start node i with: kestrel node start {} <i>",
                    dir.display()
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("devnet init failed: {e}");
                ExitCode::FAILURE
            }
        },
        Command::Load { dir } => {
            let stop = crate::load::run(&dir);
            eprintln!(
                "load stopped: {}",
                stop.err().unwrap_or_else(|| "done".into())
            );
            ExitCode::FAILURE
        }
        Command::Flood { dir, client } => {
            let stop = crate::flood::run(&dir, client);
            eprintln!(
                "flood stopped: {}",
                stop.err().unwrap_or_else(|| "done".into())
            );
            ExitCode::FAILURE
        }
    }
}
