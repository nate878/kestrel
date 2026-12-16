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

/// One frame within 100 ms, or within `left` if less (Codex 10a: no frame is credited after the
/// deadline). A closed receiver fails the test at once rather than spinning to the deadline.
async fn recv_within(
    context: &tokio::Context,
    receiver: &mut lookup::Receiver<ValidatorKey>,
    left: Duration,
) -> Result<Option<(ValidatorKey, Vec<u8>)>, String> {
    let recv = receiver.recv();
    let sleep = context.sleep(left.min(Duration::from_millis(100)));
    futures::pin_mut!(recv, sleep);
    match futures::future::select(recv, sleep).await {
        futures::future::Either::Left((Ok((from, frame)), _)) => {
            Ok(Some((from, frame.as_ref().to_vec())))
        }
        futures::future::Either::Left((Err(e), _)) => Err(format!("the receiver closed: {e}")),
        futures::future::Either::Right(_) => Ok(None),
    }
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
                primary: primary.into_iter().map(|(k, a)| (k, a.into())).collect(),
                secondary: Vec::new(),
                public: false,
            };
            let signer = HandshakeSigner::new(key(seed)).unwrap();
            let (mut net, oracle) = network(
                context.child("net").with_attribute("seed", seed),
                signer,
                &chain,
                &peers,
                8,
                1_024,
                None,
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
        let mut a_arrived = false;
        let window = std::time::Instant::now() + Duration::from_secs(10);
        while let Some(left) = window.checked_duration_since(std::time::Instant::now()) {
            for (sender, tag) in [(&mut from_a, 1u8), (&mut from_c, 3), (&mut from_d, 4)] {
                let _ = sender.send(Recipients::One(public(2)), vec![tag], false);
            }
            if let Some((from, frame)) = recv_within(&context, &mut at_b, left).await.unwrap() {
                assert!(
                    from == public(1) && frame == [1],
                    "a frame from outside the peer set or another chain arrived: {frame:?}"
                );
                a_arrived = true;
            }
        }
        assert!(a_arrived, "A's frame never arrived");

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
        while from.len() < 2
            && let Some(left) = deadline.checked_duration_since(std::time::Instant::now())
        {
            for (sender, tag) in [(&mut c_to_e, 3u8), (&mut d_to_e, 4)] {
                let _ = sender.send(Recipients::One(public(5)), vec![tag], false);
            }
            if let Some((peer, _)) = recv_within(&context, &mut at_e, left).await.unwrap() {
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
        primary: vec![(public(1), listen.into())],
        secondary: Vec::new(),
        public: false,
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
            primary: vec![(public(1), listen.into()), (public(2), free().into())],
            secondary: vec![public(3)],
            public: false,
        };
        let signer = || HandshakeSigner::new(key(1)).unwrap();
        let refused = network(context.child("a"), signer(), &CHAIN, &peers, 2, 1_024, None);
        assert!(refused.is_err());
        assert!(network(context.child("b"), signer(), &CHAIN, &peers, 3, 1_024, None).is_ok());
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
            primary: vec![(public(1), listen.into())],
            secondary: Vec::new(),
            public: false,
        };
        let signer = || HandshakeSigner::new(key(1)).unwrap();
        let refused = network(context.child("a"), signer(), &CHAIN, &peers, 2, 1_024, None);
        assert!(refused.err().unwrap().contains("in use"));
        drop(held);
        assert!(network(context.child("b"), signer(), &CHAIN, &peers, 2, 1_024, None).is_ok());
    });
}

/// PR 10b: a client links every node quickly. CW's dialer dials one peer per tick, so at
/// `local`'s 500 ms the fourth of four nodes cannot link before 1.5 s; at
/// `CLIENT_DIAL_FREQUENCY` all four take a few ticks and their handshakes (a loopback
/// measurement with a wide margin, once every listener is bound).
#[test]
fn client_links_four_nodes_within_a_second() {
    use crate::channels::{INGRESS_PEERS, TRANSACTIONS};
    set_process_chain(CHAIN).unwrap();
    let client_key = public(9);
    let nodes: Vec<(u8, SocketAddr)> = (1..=4).map(|s| (s, free())).collect();
    tokio::Runner::default().start(|context| async move {
        let mut receivers = Vec::new();
        let mut keep = Vec::new();
        for &(seed, listen) in &nodes {
            let peers = Peers {
                listen,
                primary: vec![(public(seed), listen.into())],
                secondary: vec![client_key.clone()],
                public: false,
            };
            let signer = HandshakeSigner::new(key(seed)).unwrap();
            let (mut net, oracle) = network(
                context.child("node").with_attribute("seed", seed),
                signer,
                &CHAIN,
                &peers,
                INGRESS_PEERS,
                1_024,
                None,
            )
            .unwrap();
            let (_, receiver) = net.register(TRANSACTIONS, quota(TRANSACTIONS));
            receivers.push(receiver);
            keep.push((oracle, net.start()));
        }
        // Each node's listener is bound before the timer starts (Codex 10b): a refused early
        // dial would spend the node's 1 s reservation cooldown, which is not what this measures.
        for &(_, listen) in &nodes {
            while std::net::TcpStream::connect(listen).is_err() {
                context.sleep(Duration::from_millis(5)).await;
            }
        }
        let limits = Limits::compute(&client_key);
        let started = std::time::Instant::now();
        let mut client = client(
            &context,
            HandshakeSigner::new(key(9)).unwrap(),
            &CHAIN,
            &limits,
            &nodes
                .iter()
                .map(|&(s, a)| (public(s), a.into()))
                .collect::<Vec<_>>(),
            false,
        )
        .unwrap();
        let mut linked = [false; 4];
        let deadline = started + Duration::from_secs(10);
        while linked.iter().any(|l| !l)
            && let Some(left) = deadline.checked_duration_since(std::time::Instant::now())
        {
            for (i, &(seed, _)) in nodes.iter().enumerate() {
                if !linked[i] {
                    let _ =
                        client
                            .transactions
                            .0
                            .send(Recipients::One(public(seed)), vec![1], false);
                }
            }
            for (i, receiver) in receivers.iter_mut().enumerate() {
                if !linked[i]
                    && recv_within(&context, receiver, left.min(Duration::from_millis(10)))
                        .await
                        .unwrap()
                        .is_some()
                {
                    linked[i] = true;
                }
            }
        }
        let took = started.elapsed();
        assert!(linked.iter().all(|l| *l), "a node never linked: {linked:?}");
        assert!(took < Duration::from_secs(1), "took {took:?}");
    });
}

/// This computer's LAN IPv4 address, if it has one (the address a UDP socket would send from;
/// nothing is sent).
fn lan_ip() -> Option<std::net::Ipv4Addr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// Network D1, handshake B1: on a public devnet two nodes listen on all interfaces and meet at
/// this computer's LAN address; without `public` the same peers are refused.
#[test]
fn two_nodes_handshake_over_lan() {
    let Some(ip) = lan_ip() else {
        eprintln!("no LAN address: skipped");
        return;
    };
    set_process_chain(CHAIN).unwrap();
    let port = |p: SocketAddr| SocketAddr::from((ip, p.port()));
    let (a, b) = (free(), free());
    tokio::Runner::default().start(|context| async move {
        let start = |seed: u8, me: SocketAddr, other: (u8, SocketAddr), beyond: bool| {
            let peers = Peers {
                listen: SocketAddr::from(([0, 0, 0, 0], me.port())),
                primary: vec![
                    (public(seed), port(me).into()),
                    (public(other.0), port(other.1).into()),
                ],
                secondary: Vec::new(),
                public: beyond,
            };
            network(
                context.child("lan").with_attribute("seed", seed),
                HandshakeSigner::new(key(seed)).unwrap(),
                &CHAIN,
                &peers,
                8,
                1_024,
                None,
            )
        };
        assert!(
            start(1, a, (2, b), false).is_err(),
            "release: loopback only"
        );
        let (mut net_a, _oa) = start(1, a, (2, b), true).unwrap();
        let (mut net_b, _ob) = start(2, b, (1, a), true).unwrap();
        let (mut from_a, _) = net_a.register(CHANNEL, quota(VOTES));
        let (_, mut at_b) = net_b.register(CHANNEL, quota(VOTES));
        let (_ha, _hb) = (net_a.start(), net_b.start());
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        let mut arrived = false;
        while !arrived
            && let Some(left) = deadline.checked_duration_since(std::time::Instant::now())
        {
            let _ = from_a.send(Recipients::One(public(2)), vec![7], false);
            arrived = recv_within(&context, &mut at_b, left)
                .await
                .unwrap()
                .is_some_and(|(from, frame)| from == public(1) && frame == [7]);
        }
        assert!(arrived, "A's frame never arrived over the LAN address {ip}");
    });
}
