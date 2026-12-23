//! `kestrel devnet init`, `export` and `import` (network D1, D6), and the hidden `kestrel devnet
//! load` and `flood` (D3).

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
    /// Move a never-started validator to another machine (<INDEX> <FILE>), or write a wallet's
    /// access for one (--wallet <FILE>).
    #[cfg(feature = "devnet")]
    #[command(
        after_help = "Examples:\n  kestrel devnet export 3 ./node-3.kestrel-devnet\n  kestrel devnet export --wallet ./mac.kestrel-devnet"
    )]
    Export {
        /// The validator to move: it never starts on this machine again.
        index: Option<usize>,
        /// The file to create, owner-only. Move it yourself (AirDrop, a USB stick), import it
        /// once, then delete it: it holds a key.
        file: Option<PathBuf>,
        /// Write a wallet's access to this file instead (no validator key, no wallet words).
        #[arg(long, value_name = "FILE", conflicts_with_all = ["index", "file"])]
        wallet: Option<PathBuf>,
        /// With --wallet: which client key the other machine uses, 2 or 3.
        #[arg(long, default_value_t = 2)]
        client: usize,
    },
    /// Unpack a devnet export into a new directory and make it this machine's current devnet.
    #[cfg(feature = "devnet")]
    #[command(
        after_help = "Example:\n  kestrel devnet import ./mac.kestrel-devnet ~/kestrel-devnet"
    )]
    Import {
        /// The file `kestrel devnet export` wrote.
        file: PathBuf,
        /// The directory to create; it must not exist.
        dir: PathBuf,
    },
    #[command(hide = true)]
    Load {
        dir: PathBuf,
        /// Half the transfers are new accounts' first sends, carrying their keys (M1 PR 10).
        #[arg(long)]
        first_sends: bool,
        /// Write each transfer's ID and send time to this file.
        #[arg(long, value_name = "FILE")]
        times: Option<PathBuf>,
    },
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
        #[cfg(feature = "devnet")]
        Command::Export {
            index,
            file,
            wallet,
            client,
        } => {
            let home = crate::account::home().map_err(|f| f.text);
            match (wallet, index, file) {
                (Some(wallet), None, None) => moved(
                    home.and_then(|h| crate::devnet_move::export(&h, &wallet, client)),
                    &format!("Wrote {} (client {client})", wallet.display()),
                    "On the other machine: kestrel devnet import <file> <dir>, then kestrel wallet restore. Delete the file after.",
                ),
                (None, Some(index), Some(file)) => moved(
                    home.and_then(|h| crate::devnet_move_node::export(&h, index, &file)),
                    &format!("Moved node {index} into {}", file.display()),
                    "It never starts here again. On the other machine: kestrel devnet import <file> <dir>, then kestrel node start <dir> <i>. Import it once, then delete the file.",
                ),
                _ => moved(
                    Err("Give <INDEX> <FILE> to move a validator, or --wallet <FILE>.".into()),
                    "",
                    "",
                ),
            }
        }
        #[cfg(feature = "devnet")]
        Command::Import { file, dir } => match crate::account::home()
            .map_err(|f| f.text)
            .and_then(|home| crate::devnet_move::import(&home, &file, &dir))
        {
            Ok(crate::devnet_move::Imported::Wallet(client)) => moved(
                Ok(()),
                &format!("Imported into {} (client {client})", dir.display()),
                "Now this machine's current devnet. Restore your wallet with kestrel wallet restore, then kestrel balance.",
            ),
            Ok(crate::devnet_move::Imported::Validator(index)) => moved(
                Ok(()),
                &format!("Imported node {index} into {}", dir.display()),
                &format!(
                    "Start it with: kestrel node start {} {index}. Delete the file now.",
                    dir.display()
                ),
            ),
            Err(e) => moved(Err(e), "", ""),
        },
        Command::Load {
            dir,
            first_sends,
            times,
        } => {
            let stop = crate::load::run(&dir, first_sends, times.as_deref());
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

/// Reports an export or import: `✔ done` and a note, or the error.
#[cfg(feature = "devnet")]
fn moved(result: Result<(), String>, done: &str, next: &str) -> ExitCode {
    let width = ui::width();
    match result {
        Ok(()) => {
            let ink = Ink::of(Stream::Out);
            out(&format!(
                "{}\n{}",
                ui::ok(ink, done),
                ui::note(ink, next, width)
            ));
            ExitCode::SUCCESS
        }
        Err(e) => {
            err(&ui::error(Ink::of(Stream::Err), &e, width));
            ExitCode::FAILURE
        }
    }
}
