//! Network D2's one path: K1 decides before either network starts.

use std::net::TcpListener;

use commonware_runtime::Runner as _;
use kestrel_execution::store::testing_chain::genesis;
use kestrel_signer::Record;

use super::*;
use crate::config::loopback;
use crate::net::Peers;

/// An unbound record (signer K7, never bound) stops the node at K1, before either network
/// binds its port: the key K1 did not authorize never reaches the network.
#[test]
fn k1_runs_before_the_network() {
    let dir = std::env::temp_dir().join(format!("kestrel-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let port = |l: TcpListener| l.local_addr().unwrap().port();
    let (consensus, ingress) = (
        port(TcpListener::bind("127.0.0.1:0").unwrap()),
        port(TcpListener::bind("127.0.0.1:0").unwrap()),
    );
    let g = genesis(4, 1).encode().to_vec();
    let config = tokio::Config::new().with_storage_directory(&dir);
    let data = dir.clone();
    let stop = tokio::Runner::new(config).start(|context| async move {
        kestrel_execution::store::Store::create(context.child("node"), &layout(), &g)
            .await
            .unwrap();
        drop(
            Record::provision(context.child("node").child("signer"))
                .await
                .unwrap(),
        );
        // Any key: the node stops before it uses one.
        let me: kestrel_consensus::key::ValidatorKey =
            CompositeSigningKey::from_bytes(&[1; 64], CompositePurpose::ValidatorConsensus)
                .unwrap()
                .public_key()
                .into();
        let node = Node {
            index: 0,
            data,
            genesis: g,
            key: me.clone(),
            consensus: Peers {
                listen: loopback(consensus),
                primary: vec![(me.clone(), loopback(consensus).into())],
                secondary: Vec::new(),
                public: false,
            },
            ingress: Peers {
                listen: loopback(ingress),
                primary: vec![(me, loopback(ingress).into())],
                secondary: Vec::new(),
                public: false,
            },
        };
        let stop = run(context, node, |_| {}).await;
        assert_eq!(
            crate::net::built(),
            0,
            "a network was built before K1 decided"
        );
        // While the runtime still runs every task it started: neither port is bound.
        TcpListener::bind(("127.0.0.1", consensus)).unwrap();
        TcpListener::bind(("127.0.0.1", ingress)).unwrap();
        stop
    });
    assert!(matches!(stop, Stop::Unbound), "{stop}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Network PS2 before the networks start: every configured consensus peer is a genesis
/// committee member, and this node's entry is the key K1 authorized.
#[test]
fn config_keys_must_match_the_committee() {
    let g = genesis(4, 1).encode().to_vec();
    let signing = |seed: u8| {
        CompositeSigningKey::from_bytes(&[seed; 64], CompositePurpose::ValidatorConsensus).unwrap()
    };
    let public =
        |seed: u8| -> kestrel_consensus::key::ValidatorKey { signing(seed).public_key().into() };
    let node = |me: u8, peers: &[u8]| Node {
        index: 0,
        data: std::env::temp_dir(),
        genesis: g.clone(),
        key: public(me),
        consensus: Peers {
            listen: loopback(30_000),
            primary: peers
                .iter()
                .map(|&s| (public(s), loopback(30_000).into()))
                .collect(),
            secondary: Vec::new(),
            public: false,
        },
        ingress: Peers {
            listen: loopback(31_000),
            primary: Vec::new(),
            secondary: Vec::new(),
            public: false,
        },
    };
    // The test genesis's members are seeds 1–4.
    assert!(committee_matches(&node(1, &[1, 2, 3, 4]), &signing(1)).is_ok());
    assert!(committee_matches(&node(2, &[1, 2, 3, 4]), &signing(1)).is_err());
    assert!(committee_matches(&node(1, &[1, 2, 3, 9]), &signing(1)).is_err());
    // A subset of the committee, or a consensus peer admitted only inbound, is refused
    // (Codex round 3).
    assert!(committee_matches(&node(1, &[1, 2, 3]), &signing(1)).is_err());
    let mut inbound = node(1, &[1, 2, 3, 4]);
    inbound.consensus.secondary.push(public(4));
    assert!(committee_matches(&inbound, &signing(1)).is_err());
}

/// Network D6a: a node whose export finished its marker never starts here, whatever is left.
#[test]
fn a_moved_node_is_refused() {
    let dir = std::env::temp_dir().join(format!("kestrel-run-moved-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let before = super::refuse_moved(&dir, 2);
    std::fs::write(dir.join(crate::config::MOVED), b"").unwrap();
    let after = super::refuse_moved(&dir, 2);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(before.is_ok());
    let stop = after.unwrap_err();
    assert!(stop.to_string().contains("node 2 was moved"), "{stop}");
}
