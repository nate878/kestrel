//! `kestrel help`, `kestrel --help`: the commands grouped, one short line each (owner,
//! 2026-12-16). The header comes from the stream's label (X1e); `kestrel help <command>` is
//! clap's, with its examples.

use crate::ui::{self, Ink, Style, paint};

/// The groups, in order: each command as typed and its one line.
/// The network commands; a devnet build moves a wallet's access too (network D6).
#[cfg(feature = "devnet")]
const NETWORK: &[(&str, &str)] = &[
    ("status", "Show each node's height and last block"),
    ("faucet", "Get test KSTL"),
    ("devnet init", "Create a local devnet"),
    ("devnet export", "Let another machine's wallet in"),
    ("devnet import", "Use another machine's devnet"),
];
#[cfg(not(feature = "devnet"))]
const NETWORK: &[(&str, &str)] = &[
    ("status", "Show each node's height and last block"),
    ("devnet init", "Create a local devnet"),
];

pub const GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Wallet",
        &[
            ("send", "Send KSTL, verified to finality"),
            ("receive", "Show your address and its QR code"),
            ("balance", "Show your verified balance"),
            ("history", "List the payments you sent"),
            ("wallet create", "Make a new wallet"),
            ("wallet restore", "Restore a wallet from its words"),
        ],
    ),
    ("Network", NETWORK),
    (
        "Node",
        &[
            ("node start", "Run a devnet node"),
            ("node check", "Check a node is reachable"),
        ],
    ),
];

/// The command column's width: the longest command, plus two spaces.
fn column() -> usize {
    GROUPS
        .iter()
        .flat_map(|(_, commands)| commands.iter())
        .map(|(c, _)| c.chars().count())
        .max()
        .unwrap_or(0)
        + 2
}

/// The help screen, without the header (the stream's label writes it).
pub fn text(ink: Ink) -> String {
    let width = column();
    let mut out = vec![ui::wrap(
        "A payments chain you can verify yourself.",
        2,
        ui::MAX,
    )];
    for (group, commands) in GROUPS {
        let mut block = vec![format!("  {}", paint(ink, Style::Bold, group))];
        for (command, line) in *commands {
            block.push(format!("    {command:<width$}{line}"));
        }
        out.push(block.join("\n"));
    }
    out.push(
        [
            format!(
                "  {}",
                paint(
                    ink,
                    Style::Dim,
                    "Run kestrel with no command for your home screen."
                )
            ),
            format!(
                "  {}",
                paint(
                    ink,
                    Style::Dim,
                    "Run kestrel help <command> for its examples."
                )
            ),
            format!(
                "  {}",
                paint(
                    ink,
                    Style::Dim,
                    "--json prints one JSON object instead of text."
                )
            ),
        ]
        .join("\n"),
    );
    out.join("\n\n") + "\n"
}

#[cfg(test)]
#[path = "help_tests.rs"]
mod tests;
