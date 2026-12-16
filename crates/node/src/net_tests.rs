//! Handshake B1–B2 over real loopback TCP: a frame arrives between two tracked nodes; a key
//! outside the peer set, and a node under another chain's namespace, never deliver one.

use std::net::{SocketAddr, TcpListener};
use std::time::Duration;

use commonware_p2p::{Receiver as _, Recipients, Sender as _};
use commonware_runtime::{Runner as _, tokio};
use kestrel_consensus::handshake::{HandshakeSigner, set_process_chain};
use kestrel_consensus::key::ValidatorKey;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey};
use kestrel_crypto::context::ChainId;

use super::*;

const CHAIN: ChainId = ChainId([0x4b; 32]);
const OTHER: ChainId = ChainId([0x4c; 32]);
const CHANNEL: u64 = 0;

fn key(seed: u8) -> CompositeSigningKey {
    CompositeSigningKey::from_bytes(&[seed; 64], CompositePurpose::ValidatorConsensus).unwrap()
}

fn public(seed: u8) -> ValidatorKey {
    key(seed).public_key().into()
}

/// A free loopback port.
fn free() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

#[test]
fn two_nodes_handshake_over_loopback() {
    set_process_chain(CHAIN).unwrap();
    let (a, b, c, d) = (free(), free(), free(), free());
    tokio::Runner::default().start(|context| async move {
        // B tracks A and D (but not C); A, C and D each track B.
        let start = |seed: u8, listen, chain: ChainId, primary: Vec<(ValidatorKey, SocketAddr)>| {
            let peers = Peers {
                listen,
                primary,
                secondary: Vec::new(),
            };
            let signer = HandshakeSigner::new(key(seed)).unwrap();
            let (mut net, oracle) = network(
                context.child("net").with_attribute("seed", seed),
                signer,
                &chain,
                &peers,
                8,
                1_024,
            )
            .unwrap();
            let channel = net.register(CHANNEL, crate::channels::quota(VOTES));
            (channel, oracle, net.start())
        };
        let me_and = |me: (u8, SocketAddr), other: (u8, SocketAddr)| {
            vec![(public(me.0), me.1), (public(other.0), other.1)]
        };
        let ((_, mut at_b), _b_oracle, _hb) = start(
            2,
            b,
            CHAIN,
            vec![(public(2), b), (public(1), a), (public(4), d)],
        );
        let ((mut from_a, _), _a, _ha) = start(1, a, CHAIN, me_and((1, a), (2, b)));
        let ((mut from_c, _), _c, _hc) = start(3, c, CHAIN, me_and((3, c), (2, b)));
        let ((mut from_d, _), _d, _hd) = start(4, d, OTHER, me_and((4, d), (2, b)));

        // Each sender retries for the whole 10 s window (a monotonic deadline, not a count of
        // iterations: while A's frames arrive at once an iteration takes microseconds, which
        // ended the window early on CI); only A's arrives.
        let mut got = Vec::new();
        let window = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < window {
            for (sender, tag) in [(&mut from_a, 1u8), (&mut from_c, 3), (&mut from_d, 4)] {
                let _ = sender.send(Recipients::One(public(2)), vec![tag], false);
            }
            let recv = at_b.recv();
            let sleep = context.sleep(Duration::from_millis(100));
            futures::pin_mut!(recv, sleep);
            if let futures::future::Either::Left((Ok((from, frame)), _)) =
                futures::future::select(recv, sleep).await
            {
                got.push((from, frame.as_ref().to_vec()));
            }
        }
        assert!(
            got.iter().any(|(from, f)| *from == public(1) && f == &[1]),
            "A's frame never arrived"
        );
        assert!(
            got.iter().all(|(from, _)| *from == public(1)),
            "a frame from outside the peer set or another chain arrived: {got:?}"
        );

        // Controls (Codex round 3): E (key 5) tracks C and D, and both dial it under CHAIN's
        // namespace. Both frames arrive, so above C was refused only for being untracked, and
        // D only for its chain's namespace.
        let (e, c2, d2) = (free(), free(), free());
        let ((_, mut at_e), _e, _he) = start(
            5,
            e,
            CHAIN,
            vec![(public(5), e), (public(3), c2), (public(4), d2)],
        );
        let ((mut c_to_e, _), _c2, _hc2) = start(3, c2, CHAIN, me_and((3, c2), (5, e)));
        let ((mut d_to_e, _), _d2, _hd2) = start(4, d2, CHAIN, me_and((4, d2), (5, e)));
        // Until both arrive, or 30 s pass (a monotonic deadline: C's frames arriving at once
        // must not use up D's time to dial; CI runs 49715420507 and 49695620563).
        let mut from = std::collections::BTreeSet::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while from.len() < 2 && std::time::Instant::now() < deadline {
            for (sender, tag) in [(&mut c_to_e, 3u8), (&mut d_to_e, 4)] {
                let _ = sender.send(Recipients::One(public(5)), vec![tag], false);
            }
            let recv = at_e.recv();
            let sleep = context.sleep(Duration::from_millis(100));
            futures::pin_mut!(recv, sleep);
            if let futures::future::Either::Left((Ok((peer, _)), _)) =
                futures::future::select(recv, sleep).await
            {
                from.insert(peer);
            }
        }
        assert_eq!(
            from,
            [public(3), public(4)].into_iter().collect(),
            "a control's frame never arrived"
        );
    });
}

/// Network C2 on the real transport: the receivers `net::start` registers hold, per channel,
/// its burst × the network's `max_peers` frames, and those frames at their network's
/// `MAX_MESSAGE` add up to C2's bound.
#[test]
fn queues_within_c2() {
    use crate::channels::{CONSENSUS_PEERS, INGRESS_PEERS, QUEUED_MAX, burst};
    use commonware_p2p::Receiver as _;
    set_process_chain(CHAIN).unwrap();
    let limits = Limits::compute(&public(1));
    let peers = |listen| Peers {
        listen,
        primary: vec![(public(1), listen)],
        secondary: Vec::new(),
    };
    let (consensus, ingress) = (peers(free()), peers(free()));
    tokio::Runner::default().start(|context| async move {
        let signer = HandshakeSigner::new(key(1)).unwrap();
        let nets = start(&context, signer, &CHAIN, &limits, &consensus, &ingress).unwrap();
        let on = |r: &lookup::Receiver<ValidatorKey>, channel, peers: usize, max: usize| {
            assert_eq!(
                r.capacity().get(),
                burst(channel) as usize * peers,
                "{channel}"
            );
            r.capacity().get() * max
        };
        let (cm, im) = (limits.max_message(), limits.max_message_of(&INGRESS));
        let queued = on(&nets.votes.1, VOTES, CONSENSUS_PEERS, cm)
            + on(&nets.certificates.1, CERTIFICATES, CONSENSUS_PEERS, cm)
            + on(&nets.resolver.1, RESOLVER, CONSENSUS_PEERS, cm)
            + on(&nets.backfill.1, BACKFILL, CONSENSUS_PEERS, cm)
            + on(&nets.shards.1, SHARDS, CONSENSUS_PEERS, cm)
            + on(&nets.sync.1, SYNC, CONSENSUS_PEERS, cm)
            + on(&nets.transactions.1, TRANSACTIONS, INGRESS_PEERS, im)
            + on(&nets.proofs.1, PROOFS, INGRESS_PEERS, im);
        assert_eq!(queued, limits.queued());
        assert!(queued <= QUEUED_MAX, "{queued}");
    });
}

/// More distinct peers than the network's `max_peers` (the node itself counted) is a
/// configuration error, not CW's panic.
#[test]
fn oversized_peer_set_refused() {
    set_process_chain(CHAIN).unwrap();
    tokio::Runner::default().start(|context| async move {
        let listen = free();
        let peers = Peers {
            listen,
            primary: vec![(public(1), listen), (public(2), free())],
            secondary: vec![public(3)],
        };
        let signer = || HandshakeSigner::new(key(1)).unwrap();
        let refused = network(context.child("a"), signer(), &CHAIN, &peers, 2, 1_024);
        assert!(refused.is_err());
        assert!(network(context.child("b"), signer(), &CHAIN, &peers, 3, 1_024).is_ok());
    });
}

/// A listening port another process holds is refused with an error, not CW's listener panic
/// (Codex round 3); once it is free, the network builds.
#[test]
fn occupied_port_refused() {
    set_process_chain(CHAIN).unwrap();
    tokio::Runner::default().start(|context| async move {
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let listen = held.local_addr().unwrap();
        let peers = Peers {
            listen,
            primary: vec![(public(1), listen)],
            secondary: Vec::new(),
        };
        let signer = || HandshakeSigner::new(key(1)).unwrap();
        let refused = network(context.child("a"), signer(), &CHAIN, &peers, 2, 1_024);
        assert!(refused.err().unwrap().contains("in use"));
        drop(held);
        assert!(network(context.child("b"), signer(), &CHAIN, &peers, 2, 1_024).is_ok());
    });
}
