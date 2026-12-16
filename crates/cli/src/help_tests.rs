//! The help screen: every command a person runs is listed once, and no line wraps.

use clap::CommandFactory as _;

use super::*;
use crate::ui::Plain;

/// Every visible leaf command appears in `GROUPS`, and every listed command exists.
#[test]
fn help_lists_every_command() {
    fn walk(cmd: &clap::Command, path: &str, out: &mut Vec<String>) {
        for sub in cmd.get_subcommands() {
            if sub.is_hide_set() || sub.get_name() == "help" {
                continue;
            }
            let path = if path.is_empty() {
                sub.get_name().to_string()
            } else {
                format!("{path} {}", sub.get_name())
            };
            if sub.has_subcommands() {
                walk(sub, &path, out);
            } else {
                out.push(path);
            }
        }
    }
    let mut commands = Vec::new();
    walk(&crate::Cli::command(), "", &mut commands);
    let mut listed: Vec<String> = GROUPS
        .iter()
        .flat_map(|(_, c)| c.iter().map(|(name, _)| (*name).to_string()))
        .collect();
    commands.sort();
    listed.sort();
    assert_eq!(listed, commands);
}

/// One short line each: nothing over the layout's 60 columns, so nothing wraps mid-word.
#[test]
fn help_fits_sixty_columns() {
    for line in text(Plain).lines() {
        assert!(line.chars().count() <= crate::ui::MAX, "{line:?}");
    }
}
