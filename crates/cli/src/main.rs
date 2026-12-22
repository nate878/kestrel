//! The `kestrel` command-line tool.

mod account;
mod chain;
mod devnet;
mod devnet_cmd;
#[cfg(feature = "devnet")]
mod devnet_move;
#[cfg(feature = "devnet")]
mod devnet_move_node;
#[cfg(feature = "devnet")]
mod devnet_trust;
#[cfg(feature = "devnet")]
mod faucet;
mod flood;
mod help;
mod load;
mod node;
mod node_check;
mod node_map;
mod output;
mod send;
mod session;
mod status;
mod ui;
mod wallet;

use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand};
use std::process::ExitCode;

use crate::account::Failed;
use crate::output::Stream;

/// Kestrel: a payments chain you can verify yourself.
#[derive(Parser)]
#[command(
    name = "kestrel",
    version,
    about,
    after_help = "Run kestrel help <command> for its examples."
)]
struct Cli {
    /// Print one JSON object instead of text.
    #[arg(long, global = true)]
    json: bool,
    /// Ask only devnet node <NODE> (by default nodes 0 to 7 in turn).
    #[cfg(feature = "devnet")]
    #[arg(long, global = true, value_name = "NODE")]
    node: Option<usize>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Show your address, as text and a QR code, and copy it.
    #[command(after_help = "Examples:\n  kestrel receive\n  kestrel receive --json")]
    Receive,
    /// Show your verified balance.
    #[command(after_help = "Examples:\n  kestrel balance\n  kestrel balance --json")]
    Balance,
    /// Send KSTL: confirms the full address and fee, then waits for verified finality.
    #[command(
        after_help = "Examples:\n  kestrel send            (asks for the address and the amount)\n  kestrel send 5 k1q7sl3gcsrpcyle0t66x00q0p0gz6u6lt7hxgrhaed6y3rqj7mzunqmrn7p3\n  kestrel send 0.25 k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6 lt7h xgrh aed6 y3rq j7mz unqm rn7p 3"
    )]
    Send {
        /// The amount in KSTL, such as 5 or 0.25 (asked for at a terminal when missing).
        amount: Option<String>,
        /// The address, with or without the spaces between its groups (asked for when missing).
        #[arg(num_args = 0..)]
        address: Vec<String>,
    },
    /// Get test KSTL from the devnet's faucet.
    #[cfg(feature = "devnet")]
    #[command(after_help = "Example:\n  kestrel faucet 100")]
    Faucet {
        /// The amount in KSTL, such as 100.
        amount: String,
    },
    /// List the payments this wallet sent, each verified.
    #[command(after_help = "Examples:\n  kestrel history\n  kestrel history --json")]
    History,
    /// Show each node's verified height and last block, as a table.
    #[command(after_help = "Examples:\n  kestrel status\n  kestrel status --json")]
    Status,
    /// Create or restore your wallet.
    #[command(subcommand)]
    Wallet(wallet::Command),
    /// Create and load a local devnet (test keys only).
    #[command(subcommand)]
    Devnet(devnet_cmd::Command),
    /// Run a node (on Windows, under WSL2).
    #[command(subcommand)]
    Node(node::Command),
    /// Print the shell completion script for <SHELL>, for scripts/install.sh.
    #[command(hide = true)]
    Completions { shell: clap_complete::Shell },
}

fn main() -> ExitCode {
    // Known before parsing, so help and parse errors are labelled for the mode asked (X1e).
    output::set_json(std::env::args_os().any(|a| a == "--json"));
    // Our own top-level help (owner, 2026-12-16); `kestrel help <command>` stays clap's.
    let parsed = Cli::command()
        .override_help(help::text(ui::Ink::of(Stream::Out)))
        .try_get_matches()
        .and_then(|m| Cli::from_arg_matches(&m));
    let cli = match parsed {
        Ok(cli) => cli,
        Err(e) => {
            // Help and parse errors carry the label too (X1e).
            let stream = if e.use_stderr() {
                Stream::Err
            } else {
                Stream::Out
            };
            let rendered = e.render();
            let text = if stream.colour() {
                rendered.ansi().to_string()
            } else {
                rendered.to_string()
            };
            let _ = stream.write(&text);
            return ExitCode::from(u8::try_from(e.exit_code()).unwrap_or(2));
        }
    };
    #[cfg(feature = "devnet")]
    let node = cli.node;
    #[cfg(not(feature = "devnet"))]
    let node = None;
    let json = cli.json;
    output::set_json(json);
    // `dialoguer` and `indicatif` paint through `console`: only where ours would (NO_COLOR).
    console::set_colors_enabled(Stream::Out.colour());
    console::set_colors_enabled_stderr(Stream::Err.colour());
    let Some(command) = cli.command else {
        return finish(status::home(json, node), json);
    };
    match command {
        Command::Status => finish(status::status(json, node), json),
        Command::Receive => finish(account::receive(json), json),
        Command::Balance => finish(account::balance(json, node), json),
        Command::Send { amount, address } => {
            finish(send::run(json, node, amount.as_deref(), &address), json)
        }
        #[cfg(feature = "devnet")]
        Command::Faucet { amount } => finish(faucet::run(json, node, &amount), json),
        Command::History => finish(account::history(json, node), json),
        Command::Wallet(command) => wallet::run(command, json),
        Command::Devnet(command) => devnet_cmd::run(command),
        Command::Node(command) => node::run(command),
        Command::Completions { shell } => completions(shell),
    }
}

/// The completion script, raw on stdout: it is code, so X1e's label is a shell comment.
fn completions(shell: clap_complete::Shell) -> ExitCode {
    use std::io::Write as _;
    let mut script = Vec::new();
    clap_complete::generate(shell, &mut Cli::command(), "kestrel", &mut script);
    let script = labelled_script(&String::from_utf8_lossy(&script));
    let mut out = std::io::stdout().lock();
    match out.write_all(script.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// X1e's label as a comment, after a first `#compdef` line: zsh reads only the first line for
/// its tag (Codex 10c).
fn labelled_script(script: &str) -> String {
    let label = if output::devnet() {
        "# Kestrel · DEVNET\n"
    } else {
        "# Kestrel\n"
    };
    match script.split_once('\n') {
        Some((first, rest)) if first.starts_with("#compdef") => format!("{first}\n{label}{rest}"),
        _ => format!("{label}{script}"),
    }
}

/// A command's end: nothing more on success; otherwise its one line on standard error (a JSON
/// object with `--json`) and its exit status.
pub fn finish(result: Result<(), Failed>, json: bool) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failed) => {
            if json {
                output::err(&output::json(serde_json::json!({ "error": failed.text })));
            } else {
                output::err(&ui::error(
                    ui::Ink::of(Stream::Err),
                    &failed.text,
                    ui::width(),
                ));
            }
            ExitCode::from(failed.code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// zsh's tag stays on the first line; the label follows it (Codex 10c).
    #[test]
    fn completion_scripts_keep_zsh_tag_first() {
        for shell in [clap_complete::Shell::Zsh, clap_complete::Shell::Bash] {
            let mut raw = Vec::new();
            clap_complete::generate(shell, &mut Cli::command(), "kestrel", &mut raw);
            let script = labelled_script(&String::from_utf8_lossy(&raw));
            let mut lines = script.lines();
            if shell == clap_complete::Shell::Zsh {
                assert_eq!(lines.next(), Some("#compdef kestrel"));
            }
            assert!(lines.next().is_some_and(|l| l.starts_with("# Kestrel")));
        }
    }

    /// `kestrel help <command>` shows examples for every command a person runs.
    #[test]
    fn help_has_examples() {
        fn walk(cmd: &clap::Command, path: &str, missing: &mut Vec<String>) {
            for sub in cmd.get_subcommands() {
                if sub.is_hide_set() || sub.get_name() == "help" {
                    continue;
                }
                let path = format!("{path} {}", sub.get_name());
                if sub.has_subcommands() {
                    walk(sub, &path, missing);
                } else if !sub
                    .get_after_help()
                    .is_some_and(|h| h.to_string().contains("kestrel "))
                {
                    missing.push(path);
                }
            }
        }
        let mut missing = Vec::new();
        walk(&Cli::command(), "kestrel", &mut missing);
        assert!(missing.is_empty(), "no examples: {missing:?}");
    }
}
