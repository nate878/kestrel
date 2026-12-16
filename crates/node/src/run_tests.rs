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
            chain: kestrel_protocol::genesis::chain_id(&g),
            genesis: g,
            key: me.clone(),
            consensus: Peers {
                listen: loopback(consensus),
                primary: vec![(me.clone(), loopback(consensus))],
                secondary: Vec::new(),
            },
            ingress: Peers {
                listen: loopback(ingress),
                primary: vec![(me, loopback(ingress))],
                secondary: Vec::new(),
            },
        };
        run(context, node, |_| {}).await
    });
    assert!(matches!(stop, Stop::Unbound), "{stop}");
    // Neither port was ever bound.
    TcpListener::bind(("127.0.0.1", consensus)).unwrap();
    TcpListener::bind(("127.0.0.1", ingress)).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}
