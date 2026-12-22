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
    assert!(init(&dir, 5, &[]).is_err());
    assert!(init(&dir, 22, &[]).is_err());
    assert!(!dir.exists());
}

/// An init stopped before its end leaves its directory marked unfinished: no node starts from
/// it, nothing loads it, and init refuses it until it is removed by hand (network D1, D2).
#[test]
fn interrupted_init_is_refused() {
    let dir = scratch("interrupted");
    begin(&dir).unwrap();
    stage(&dir, 4, endpoints(4, &[]).unwrap()).unwrap();
    assert!(dir.join(kestrel_node::config::UNFINISHED).exists());
    let err = Devnet::load(&dir, false).unwrap_err();
    assert!(err.contains("unfinished"), "{err}");
    assert!(init(&dir, 4, &[]).unwrap_err().contains("exists"));
    std::fs::remove_dir_all(&dir).unwrap();
    let devnet = init(&dir, 4, &[]).unwrap();
    assert!(!dir.join(kestrel_node::config::UNFINISHED).exists());
    assert_eq!(Devnet::load(&dir, false).unwrap(), devnet);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two inits racing on one directory: one creates it, the other is refused and touches nothing
/// of the winner's (owner, #110).
#[test]
fn concurrent_inits_one_wins() {
    let dir = scratch("race");
    let runs: Vec<_> = (0..2)
        .map(|_| {
            let dir = dir.clone();
            std::thread::spawn(move || init(&dir, 4, &[]))
        })
        .collect();
    let results: Vec<_> = runs.into_iter().map(|r| r.join().unwrap()).collect();
    let won: Vec<_> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
    assert_eq!(won.len(), 1, "{results:?}");
    assert_eq!(&Devnet::load(&dir, false).unwrap(), won[0]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every node's record holds its devnet.json key, bound to the genesis's chain (K1 starts it
/// as a voter), and every node's stores open on that genesis.
#[test]
fn init_provisions_then_binds() {
    let dir = scratch("binds");
    let devnet = init(&dir, 4, &[]).unwrap();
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
    let (first, second) = (init(&a, 4, &[]).unwrap(), init(&b, 4, &[]).unwrap());
    assert_eq!(keys(&first).len(), 4 + CLIENTS);
    assert!(keys(&first).is_disjoint(&keys(&second)));
    for (k, client) in first.clients.iter().enumerate() {
        let key: ValidatorKey = client_key(&a, k).unwrap().public_key().into();
        assert_eq!(&key, client);
    }
    assert!(init(&a, 4, &[]).unwrap_err().contains("exists"));
    std::fs::remove_dir_all(&a).unwrap();
    std::fs::remove_dir_all(&b).unwrap();
}

/// Codex round 1, High: the devnet directory is owner-only, so no other user can read a
/// signer record's key copies, whatever the umask.
#[test]
fn devnet_dir_is_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = scratch("mode");
    init(&dir, 4, &[]).unwrap();
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "{mode:o}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Network D1: `--host` gives each node its host and port, in order; the next port is its
/// ingress. Bad input is refused before anything is created, and a build without the `devnet`
/// feature refuses any host beyond loopback.
#[test]
fn devnet_hosts_checked_before_init() {
    let hosts = |h: &[&str]| h.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    let four = hosts(&[
        "127.0.0.1:30000",
        "127.0.0.1:30002",
        "127.0.0.1:30004",
        "127.0.0.1:40000",
    ]);
    let got = endpoints(4, &four).unwrap();
    assert_eq!(got[1], (Some("127.0.0.1".into()), 30_002, 30_003));
    assert!(endpoints(4, &four[..3]).is_err(), "one per node");
    for bad in [
        "127.0.0.1",
        "127.0.0.1:0",
        "127.0.0.1:65535",
        "[::1]:30000",
        "a b:30000",
    ] {
        let mut h = four.clone();
        h[0] = bad.into();
        assert!(endpoints(4, &h).is_err(), "{bad}");
    }
    let mut overlap = four.clone();
    overlap[1] = "127.0.0.1:30001".into();
    assert!(endpoints(4, &overlap).unwrap_err().contains("overlaps"));
    let mut public = four;
    public[3] = "203.0.113.7:30000".into();
    assert_eq!(endpoints(4, &public).is_ok(), crate::output::devnet());
}
