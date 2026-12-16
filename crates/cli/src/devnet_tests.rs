//! Network D1 and D2's provisioning: `kestrel devnet init`.

use std::collections::BTreeSet;

use commonware_runtime::tokio;
use kestrel_node::config::Devnet;
use kestrel_node::start::{self, Begin};

use super::*;

/// A fresh, absent directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kestrel-devnet-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = remove_stale_staging(&dir);
    dir
}

#[test]
fn devnet_init_admits_w1_sizes() {
    for n in [4, 7, 10, 13, 16, 19] {
        assert!(admits(n), "{n}");
    }
    for n in [0, 1, 3, 5, 6, 20, 22] {
        assert!(!admits(n), "{n}");
    }
    let dir = scratch("sizes");
    assert!(init(&dir, 5).is_err());
    assert!(init(&dir, 22).is_err());
    assert!(!dir.exists());
}

/// An init stopped before its rename leaves only the staging directory, which is not a devnet
/// and which the next init removes.
#[test]
fn interrupted_init_leaves_nothing() {
    let dir = scratch("interrupted");
    let staged = staging(&dir).unwrap();
    stage(&staged, 4).unwrap();
    assert!(!dir.exists());
    assert!(Devnet::load(&dir).is_err());
    let devnet = init(&dir, 4).unwrap();
    assert!(!staged.exists());
    assert_eq!(Devnet::load(&dir).unwrap(), devnet);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every node's record holds its devnet.json key, bound to the genesis's chain (K1 starts it
/// as a voter), and every node's stores open on that genesis.
#[test]
fn init_provisions_then_binds() {
    let dir = scratch("binds");
    let devnet = init(&dir, 4).unwrap();
    let genesis = std::fs::read(dir.join(&devnet.genesis)).unwrap();
    let chain = chain_id(&genesis);
    for (i, entry) in devnet.nodes.iter().enumerate() {
        let config = tokio::Config::new().with_storage_directory(dir.join(format!("node-{i}")));
        let genesis = genesis.clone();
        let (key, started_chain) = tokio::Runner::new(config).start(|context| async move {
            let running = start::start(
                context.child("node"),
                start::Config {
                    layout: kestrel_node::run::layout(),
                    genesis,
                    votes: true,
                    charge: None,
                    begin: Begin::Genesis,
                },
            )
            .await
            .map_err(|stop| format!("node {i}: {stop}"))
            .unwrap();
            let key = running.key.as_ref().expect("a voter's key").public_key();
            (ValidatorKey::from(key), running.chain_id)
        });
        assert_eq!(key, entry.key, "node {i}");
        assert_eq!(started_chain, chain, "node {i}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two inits share no consensus or client key, and an existing directory is refused.
#[test]
fn init_draws_fresh_identities() {
    let (a, b) = (scratch("fresh-a"), scratch("fresh-b"));
    let keys = |d: &Devnet| -> BTreeSet<ValidatorKey> {
        d.nodes
            .iter()
            .map(|n| n.key.clone())
            .chain(d.clients.iter().cloned())
            .collect()
    };
    let (first, second) = (init(&a, 4).unwrap(), init(&b, 4).unwrap());
    assert_eq!(keys(&first).len(), 4 + CLIENTS);
    assert!(keys(&first).is_disjoint(&keys(&second)));
    for (k, client) in first.clients.iter().enumerate() {
        let key: ValidatorKey = client_key(&a, k).unwrap().public_key().into();
        assert_eq!(&key, client);
    }
    assert!(init(&a, 4).unwrap_err().contains("exists"));
    std::fs::remove_dir_all(&a).unwrap();
    std::fs::remove_dir_all(&b).unwrap();
}

/// Codex round 1, High: the devnet directory is owner-only, so no other user can read a
/// signer record's key copies, whatever the umask.
#[test]
fn devnet_dir_is_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = scratch("mode");
    init(&dir, 4).unwrap();
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "{mode:o}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Codex round 1, High: a staging directory is never a devnet a node starts from, and each
/// init stages in its own directory.
#[test]
fn staging_is_not_startable() {
    let dir = scratch("staged");
    let staged = staging(&dir).unwrap();
    stage(&staged, 4).unwrap();
    let devnet = Devnet::load(&staged).unwrap();
    assert!(devnet.node(&staged, 0).is_err());
    let mark = format!("{}{}", kestrel_node::config::STAGING, std::process::id());
    assert!(staged.to_string_lossy().ends_with(&mark));
    std::fs::remove_dir_all(&staged).unwrap();
}
