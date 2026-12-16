//! The home screen's layout, at a fixed width and without colour; its menu names real commands.

use super::view::{MENU, chain_line, home_text};
use super::*;
use crate::ui::Plain;

fn sample(address: Option<Address>, balance: Option<u64>) -> Home {
    Home {
        address,
        balance,
        height: Some(131_825),
        answered: 4,
        nodes: 4,
        note: None,
    }
}

#[test]
fn home_shows_balance_address_and_menu() {
    let address = Address::from_hash([7; 32]);
    let home = sample(Some(address), Some(1_000 * output::UNIT));
    assert_eq!(chain_line(&home), "block 131,825 · 4/4 nodes");
    let text = home_text(&home, Plain, 60);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "  Balance   1,000.00 KSTL");
    assert!(lines[1].starts_with("  Address   k1"), "{text}");
    // The address on two lines, the second aligned under the first.
    assert!(
        lines[2].starts_with("            ") && !lines[2].trim().is_empty(),
        "{text}"
    );
    assert!(
        text.contains("  Wallet    send · receive · balance · history"),
        "{text}"
    );
    for line in text.lines() {
        assert!(line.chars().count() <= 60, "{line:?}");
    }
}

#[test]
fn home_without_wallet_or_chain_says_what_to_do() {
    let home = Home {
        address: None,
        balance: None,
        height: None,
        answered: 0,
        nodes: 0,
        note: Some("This build has no chain to use yet.".into()),
    };
    assert_eq!(chain_line(&home), "no chain");
    let text = home_text(&home, Plain, 60);
    assert!(text.contains("  Balance   —"), "{text}");
    assert!(text.contains("  Address   kestrel wallet create"), "{text}");
    assert!(
        text.contains("This build has no chain to use yet."),
        "{text}"
    );
}

/// Every command the menu names is one `help` lists.
#[test]
fn home_menu_names_real_commands() {
    let listed: Vec<&str> = crate::help::GROUPS
        .iter()
        .flat_map(|(_, c)| c.iter().map(|(name, _)| *name))
        .collect();
    for (group, items) in MENU {
        assert!(
            crate::help::GROUPS.iter().any(|(g, _)| g == group),
            "{group}"
        );
        for item in items.split(" · ") {
            assert!(listed.contains(&item), "{item}");
        }
    }
}
