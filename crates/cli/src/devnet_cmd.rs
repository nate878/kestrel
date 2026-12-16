//! `kestrel devnet init` and the hidden `kestrel devnet load` (network D1, D3).

use std::path::PathBuf;
use std::process::ExitCode;

use crate::output::{Stream, err, out};
use crate::ui::{self, Ink};

use clap::Subcommand;

#[derive(Subcommand)]
pub enum Command {
    /// Create a devnet of <VALIDATORS> nodes in <DIR>, a new directory.
    #[command(
        after_help = "Examples:\n  kestrel devnet init ./devnet --validators 4\n  kestrel devnet init ./devnet --validators 4 --host 203.0.113.5:30000 --host 203.0.113.5:30002 --host 203.0.113.5:30004 --host 198.51.100.7:30000"
    )]
    Init {
        /// Where to create it; it must not exist.
        dir: PathBuf,
        /// How many validators: 4, 7, 10, 13, 16 or 19.
        #[arg(long)]
        validators: usize,
        /// Node i's host and port (once per node, in order): an IPv4 address; the port is
        /// its consensus port and the next is its ingress. IPv4 only. Without it, every node is on this
        /// computer. Beyond loopback in a devnet build only.
        #[arg(long = "host", value_name = "HOST:PORT")]
        hosts: Vec<String>,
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
        Command::Init {
            dir,
            validators,
            hosts,
        } => match crate::devnet::init(&dir, validators, &hosts) {
            Ok(devnet) => {
                let (ink, width) = (Ink::of(Stream::Out), ui::width());
                out(&format!(
                    "{}\n\n{}",
                    ui::rule(ink, "Devnet", width),
                    ui::ok(ink, &format!("Created {} validators", devnet.nodes.len())),
                ));
                out(&format!(
                    "    {}",
                    ui::paint(ink, ui::Style::Dim, &format!("in {}", dir.display()))
                ));
                #[cfg(feature = "devnet")]
                {
                    // X1a: it becomes the machine's current devnet, for the wallet commands.
                    let recorded = crate::account::home().map_err(|f| f.text).and_then(|home| {
                        crate::devnet_trust::record(&home, &dir)?;
                        Ok(crate::devnet_trust::selector(&home))
                    });
                    match recorded {
                        Ok(selector) => out(&format!(
                            "\n{}\n\n{}\n    mkdir -p \"$B/.kestrel\" && cp {} \"$B/.kestrel/\"",
                            ui::ok(ink, "Now this machine's current devnet"),
                            ui::note(ink, "For a wallet in a second HOME ($B), copy it:", width),
                            selector.display()
                        )),
                        Err(e) => {
                            err(&ui::error(
                                Ink::of(Stream::Err),
                                &format!("Cannot make it the current devnet: {e}."),
                                width,
                            ));
                            return ExitCode::FAILURE;
                        }
                    }
                }
                out(&format!(
                    "\n{}\n    kestrel node start {} <i>",
                    ui::note(ink, "Start node i with:", width),
                    dir.display()
                ));
                ExitCode::SUCCESS
            }
            Err(e) => {
                err(&ui::error(
                    Ink::of(Stream::Err),
                    &format!("devnet init failed: {e}"),
                    ui::width(),
                ));
                ExitCode::FAILURE
            }
        },
        Command::Load { dir } => {
            let stop = crate::load::run(&dir);
            err(&format!(
                "load stopped: {}",
                stop.err().unwrap_or_else(|| "done".into())
            ));
            ExitCode::FAILURE
        }
        Command::Flood { dir, client } => {
            let stop = crate::flood::run(&dir, client);
            err(&format!(
                "flood stopped: {}",
                stop.err().unwrap_or_else(|| "done".into())
            ));
            ExitCode::FAILURE
        }
    }
}
