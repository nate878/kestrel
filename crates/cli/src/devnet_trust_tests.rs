//! X1a and X1e: the selector, the unfinished-init refusal and the client-key lock.

use std::path::PathBuf;

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kestrel-select-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A home with a devnet of 4 made in it and recorded as current.
fn devnet(root: &Path, name: &str) -> (PathBuf, PathBuf) {
    let home = root.join(format!("home-{name}"));
    std::fs::create_dir_all(&home).unwrap();
    let dir = root.join(name);
    crate::devnet::init(&dir, 4, &[]).unwrap();
    record(&home, &dir).unwrap();
    (home, dir)
}

#[test]
fn devnet_pins_current_devnet() {
    let root = scratch("pins");
    let (home, dir) = devnet(&root, "a");
    let selected = select(&home).unwrap();
    let devnet = Devnet::load(&dir, true).unwrap();
    assert_eq!(
        selected.genesis,
        std::fs::read(dir.join(&devnet.genesis)).unwrap()
    );
    let (pins, _) = crate::chain::pins(&selected.genesis).unwrap();
    assert_eq!(
        *pins.chain_id(),
        kestrel_protocol::genesis::chain_id(&selected.genesis)
    );
}

/// X1a: the selector is read once; a devnet made current mid-command changes nothing of it.
#[test]
fn selector_change_mid_command_ignored() {
    let root = scratch("change");
    let (home, _) = devnet(&root, "a");
    let selected = select(&home).unwrap();
    let other = root.join("b");
    crate::devnet::init(&other, 4, &[]).unwrap();
    record(&home, &other).unwrap();
    let (pins, _) = crate::chain::pins(&selected.genesis).unwrap();
    let after = select(&home);
    // The new devnet is a new chain; the running command keeps the one it read.
    let now = kestrel_protocol::genesis::chain_id(&after.unwrap().genesis);
    assert_ne!(*pins.chain_id(), now);
    assert_eq!(
        *pins.chain_id(),
        kestrel_protocol::genesis::chain_id(&selected.genesis)
    );
}

#[test]
fn unfinished_devnet_refused() {
    let root = scratch("unfinished");
    let (home, dir) = devnet(&root, "a");
    std::fs::write(dir.join(kestrel_node::config::UNFINISHED), b"").unwrap();
    let e = select(&home).err().unwrap();
    assert!(e.contains("unfinished devnet init"), "{e}");
}

/// X1e: a second wallet command on the devnet, under another HOME, is refused while the first
/// runs, and runs once it ends.
#[test]
fn second_wallet_command_refused() {
    let root = scratch("lock");
    let (home, dir) = devnet(&root, "a");
    let other = root.join("home-b");
    std::fs::create_dir_all(&other).unwrap();
    record(&other, &dir).unwrap();
    let first = select(&home).unwrap();
    assert_eq!(
        select(&other).err().as_deref(),
        Some("Another wallet command is running on this devnet.")
    );
    drop(first);
    assert!(select(&other).is_ok());
}

#[test]
fn missing_selector_says_what_to_do() {
    let root = scratch("missing");
    let e = select(&root).err().unwrap();
    assert!(e.starts_with("No devnet on this machine yet."), "{e}");
}

/// X1b: `devnet.json` chooses only whom to ask; a genesis file it names is never the trust root.
#[test]
fn node_list_cannot_choose_genesis() {
    let root = scratch("genesis");
    let (home, dir) = devnet(&root, "a");
    let (_, other) = devnet(&root, "b");
    std::fs::copy(other.join("genesis"), dir.join("planted")).unwrap();
    let config = dir.join("devnet.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
    json["genesis"] = "planted".into();
    std::fs::write(&config, serde_json::to_vec(&json).unwrap()).unwrap();
    record(&home, &dir).unwrap();
    let selected = select(&home).unwrap();
    assert_eq!(
        selected.genesis,
        std::fs::read(dir.join("genesis")).unwrap()
    );
}

/// D6: the selector's client line is one digit, 1 to 3; anything else is not a selector.
#[test]
fn selector_client_line_strict() {
    assert_eq!(
        parse_selector("/d\n"),
        Some((PathBuf::from("/d"), WALLET_CLIENT))
    );
    assert_eq!(parse_selector("/d\n2\n"), Some((PathBuf::from("/d"), 2)));
    for bad in [
        "/d\n+2\n",
        "/d\n02\n",
        "/d\n0\n",
        "/d\n4\n",
        "/d\n2\n3\n",
        "d\n",
    ] {
        assert_eq!(parse_selector(bad), None, "{bad:?}");
    }
}
