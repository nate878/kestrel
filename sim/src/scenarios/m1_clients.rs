//! Clients and the two networks (network PS1, C1, T6; decision 0052), n = 4.
//!
//! - `m1_client_cannot_vote`: a client registers every consensus channel on the consensus
//!   network and sends malformed frames on each, and on its two ingress channels. The consensus
//!   network tracks only the committee, so nothing reaches a member: no member blocks it, and
//!   the chain finalizes. Control, in the same test: with the client in the consensus
//!   network's peer set (in place of member 3, down in both cases, as the network holds at
//!   most n peers), its frames arrive and the running members block it (T6).
//! - `m1_flooded_peer`: member 3, down, floods the five consensus channels with frames of the
//!   consensus network's `MAX_MESSAGE`, and a client floods both ingress channels with frames
//!   of the ingress network's. The other members finalize, an honest client's first send
//!   commits, and its proof requests are answered. The simulated network queues without
//!   bound (C2, Scope), so this proves liveness, not memory; the flooders send within their
//!   50 Mbps uplink. Member 3 also floods the sync channel (decision 0053, D-2, D-7): frames of
//!   the channel's limit that do not decode, dropped without blocking it, and valid `State` and
//!   `Blocks` requests at the channel's rate, which the members answer (counted by the flooder's
//!   request ids). An honest member's sync request is served while the flood still runs.

use std::time::Duration;

use commonware_p2p::simulated::{Link, Oracle};
use commonware_p2p::{Manager as _, Recipients, Sender as _, TrackedPeers};
use commonware_runtime::{Clock as _, Runner as _, Spawner as _, Supervisor as _, deterministic};
use commonware_utils::Probability;
use commonware_utils::ordered::Set;
use kestrel_consensus::key::ValidatorKey;
use kestrel_node::channels::{
    BACKFILL, CERTIFICATES, CONSENSUS, INGRESS, Limits, RESOLVER, SHARDS, SYNC, SYNC_MAX, VOTES,
    quota,
};
use kestrel_node::sync::key::{Blocks, Key};
use kestrel_wallet::frame::{self, Kind, Status};

use crate::coded::ingress;
use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;
use crate::scenarios::m1_client_payments::{spare_nonce, state_request, until_spare_nonce};

const N: usize = 4;

/// Registers `peer`'s five consensus channels on `oracle`; returns their senders.
async fn consensus_senders(
    oracle: &Oracle<ValidatorKey, deterministic::Context>,
    peer: &ValidatorKey,
) -> Vec<(u64, ingress::Channel)> {
    let control = oracle.control(peer.clone());
    let mut channels = Vec::new();
    for id in CONSENSUS {
        channels.push((id, control.register(id, quota(id)).await.expect("register")));
    }
    channels
}

/// Every peer that blocked `peer` on `oracle`.
async fn blockers(
    oracle: &Oracle<ValidatorKey, deterministic::Context>,
    peer: &ValidatorKey,
) -> Vec<ValidatorKey> {
    oracle
        .blocked()
        .await
        .expect("the oracle")
        .into_iter()
        .filter(|(_, blocked)| blocked == peer)
        .map(|(by, _)| by)
        .collect()
}

/// One run: the client's malformed frames on every channel of both networks, with the client
/// on the consensus network's peer set when `tracked` (the control). Returns the members that
/// blocked it there, and on the ingress network.
fn cannot_vote(seed: u64, tracked: bool) -> (usize, usize) {
    runner(seed, Duration::from_secs(120)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::IDLE,
        )
        .await;
        // Member 3 stays down in both cases: the control's peer set holds the client in its
        // place, as the consensus network holds at most n peers.
        sim.start_all_but(3).await;
        sim.context.sleep(Duration::from_secs(3)).await;
        let from = ms(sim.context.current());
        sim.meter.open(sim.context.current());
        let client = ingress::clients()[2].clone();
        let members = sim.validators.keys[..3].to_vec();
        // Both arms link the client to every running member on the consensus network; only
        // the peer set differs (Codex 7b round 1).
        let link = Link {
            latency: Duration::from_millis(20),
            jitter: Duration::ZERO,
            success_rate: Probability::new(1, 1).expect("one"),
        };
        for member in &members {
            for (a, b) in [(&client, member), (member, &client)] {
                sim.oracle
                    .add_link(a.clone(), b.clone(), link.clone())
                    .await
                    .expect("link");
            }
        }
        if tracked {
            let primary: Set<ValidatorKey> = members.clone().try_into().expect("members");
            let secondary: Set<ValidatorKey> = vec![client.clone()].try_into().expect("client");
            let _ = sim
                .oracle
                .manager()
                .track(1, TrackedPeers::new(primary, secondary));
        }
        sim.context.sleep(Duration::from_millis(100)).await;
        let mut consensus = consensus_senders(&sim.oracle, &client).await;
        let mut clients = ingress::register(&sim.ingress, &client).await;
        // A frame no consensus component decodes, under every consensus channel's limit.
        let junk = vec![0xee; 64];
        for _ in 0..10 {
            for (_, (sender, _)) in &mut consensus {
                let _ = sender.send(Recipients::Some(members.clone()), junk.clone(), false);
            }
            let to = Recipients::Some(members.clone());
            let _ = clients.transactions.0.send(to.clone(), junk.clone(), false);
            let _ = clients.proofs.0.send(to, junk.clone(), false);
            sim.context.sleep(Duration::from_millis(200)).await;
        }
        let blocked = (
            blockers(&sim.oracle, &client).await.len(),
            blockers(&sim.ingress, &client).await.len(),
        );
        let report = sim.finish(from, Duration::from_secs(2)).await;
        assert!(
            report.final_blocks > 0,
            "the chain stopped finalizing:\n{report}"
        );
        assert!(report.complete(), "{report}");
        blocked
    })
}

/// PS1: a client's frames on the consensus network reach no member; its malformed frames on
/// the ingress network are dropped (T2), not blocked. The control shows the observation works:
/// tracked on the consensus network, the client is blocked by every member (T6).
#[test]
fn m1_client_cannot_vote() {
    let (consensus, ingress) = cannot_vote(0xc1, false);
    assert_eq!(
        (consensus, ingress),
        (0, 0),
        "a member saw the client's frames"
    );
    let (consensus, ingress) = cannot_vote(0xc1, true);
    assert_eq!(
        consensus,
        N - 1,
        "control: tracked, the client is not blocked by every running member"
    );
    assert_eq!(ingress, 0);
}

/// C1 and T6 under a flood on both networks.
#[test]
fn m1_flooded_peer() {
    let seed = 0xf1;
    runner(seed, Duration::from_secs(180)).start(|context| async move {
        let load = Load {
            spare: true,
            ..Load::IDLE
        };
        let mut sim = Coded::new(context, Validators::equal(N), Home::healthy(seed), load).await;
        sim.start_all_but(3).await;
        sim.context.sleep(Duration::from_secs(3)).await;
        let from = ms(sim.context.current());
        sim.meter.open(sim.context.current());
        let limits = Limits::compute(&sim.validators.keys[0]);
        let honest: Vec<ValidatorKey> = sim.validators.keys[..3].to_vec();

        // Member 3 floods the consensus network, client 2 the ingress network, for 20 s.
        let consensus_max = limits.max_message();
        let ingress_max = limits.max_message_of(&INGRESS);
        let mut flooder = consensus_senders(&sim.oracle, &sim.validators.keys[3]).await;
        let (mut sync_flood, mut sync_in) = sim
            .oracle
            .control(sim.validators.keys[3].clone())
            .register(SYNC, quota(SYNC))
            .await
            .expect("register");
        // Valid sync requests: member 0's offer at its tip, and its newest blocks.
        let (x, offer) = {
            let shared = sim.store(0).expect("member 0").shared();
            let slot = shared.read().await;
            slot.as_ref()
                .expect("member 0")
                .sync_offer()
                .await
                .expect("the offer")
        };
        let requests = [
            Key::State(commonware_storage::qmdb::sync::Request::Operations {
                size: commonware_storage::merkle::Location::new(offer.range.end),
                start: commonware_storage::merkle::Location::new(offer.range.start),
                max_ops: commonware_utils::NZU64!(kestrel_execution::state::FETCH_BATCH),
            }),
            Key::Blocks {
                top: x.height,
                count: u16::try_from(x.height + 1).unwrap_or(256).min(256),
            },
        ];
        // The flooder's own replies, by request kind (State, Blocks), each tagged a response
        // (CW `p2p/wire.rs:164`) to a valid request it sent: odd ids, the kind by `id / 2 % 2`.
        let replied: std::sync::Arc<[std::sync::atomic::AtomicUsize; 2]> =
            std::sync::Arc::default();
        let reader = sim.context.child("replies").spawn({
            let replied = replied.clone();
            move |_| async move {
                while let Ok((_, reply)) = commonware_p2p::Receiver::recv(&mut sync_in).await {
                    let reply: &[u8] = reply.as_ref();
                    let (Some(id), Some(1)) = (reply.get(..8), reply.get(8).copied()) else {
                        continue;
                    };
                    let id = u64::from_be_bytes(id.try_into().unwrap_or_default()) % 8;
                    if id % 2 == 1 {
                        replied[usize::try_from(id / 2 % 2).unwrap_or(0)]
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
        });
        let flooding_sync = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));

        let mut flooding = ingress::register(&sim.ingress, &ingress::clients()[2]).await;
        let flood = sim.context.child("flood").spawn({
            let honest = honest.clone();
            let flooding_sync = flooding_sync.clone();
            move |context| async move {
                // Frames the network took for at least one member: (consensus, ingress, sync).
                let mut sent = (0usize, 0usize, 0usize);
                for round in 0..40u32 {
                    // The sync channel's rate, 16 a second: undecodable frames (a request whose
                    // tag is not one), one in eight at the channel's limit so the flood stays
                    // within its 50 Mbps uplink (3 MiB a second to three members), and valid
                    // requests.
                    for n in 0..8u64 {
                        let id = u64::from(round) * 8 + n;
                        let frame = if n % 2 == 0 {
                            let len = if n == 0 && round % 2 == 0 {
                                SYNC_MAX
                            } else {
                                64
                            };
                            let mut frame = vec![0xee; len];
                            frame[..8].copy_from_slice(&id.to_be_bytes());
                            frame
                        } else {
                            let key = &requests[usize::try_from(n / 2 % 2).unwrap_or(0)];
                            let mut frame = id.to_be_bytes().to_vec();
                            frame.push(0);
                            frame.extend_from_slice(&commonware_codec::Encode::encode(key));
                            frame
                        };
                        let to = Recipients::Some(honest.clone());
                        sent.2 += usize::from(!sync_flood.send(to, frame, false).is_empty());
                        context.sleep(Duration::from_millis(62)).await;
                    }
                    if round >= 20 && round % 4 == 0 {
                        // A small malformed vote, which Simplex decodes and blocks the sender
                        // for (T6): it shows the flooder's frames reach the members. Only in
                        // the flood's second half: a block cuts every channel, the sync flood's
                        // too. Frames of
                        // `MAX_MESSAGE` pass only the backfill channel's limit, and marshal's
                        // resolver drops a frame it cannot decode without blocking.
                        if let Some((_, (votes, _))) =
                            flooder.iter_mut().find(|(id, _)| *id == VOTES)
                        {
                            let to = Recipients::Some(honest.clone());
                            sent.0 +=
                                usize::from(!votes.send(to, vec![0xee; 64], false).is_empty());
                        }
                        for (id, (sender, _)) in &mut flooder {
                            assert!([VOTES, CERTIFICATES, RESOLVER, BACKFILL, SHARDS].contains(id));
                            let frame = vec![0xee; consensus_max];
                            let to = Recipients::Some(honest.clone());
                            sent.0 += usize::from(!sender.send(to, frame, false).is_empty());
                        }
                    }
                    for (sender, _) in [&mut flooding.transactions, &mut flooding.proofs] {
                        let frame = vec![0xee; ingress_max];
                        let to = Recipients::Some(honest.clone());
                        sent.1 += usize::from(!sender.send(to, frame, false).is_empty());
                    }
                    context.sleep(Duration::from_millis(4)).await;
                }
                flooding_sync.store(false, std::sync::atomic::Ordering::Relaxed);
                sent
            }
        });

        // An honest member's sync request, made as the flood starts, is served while it runs:
        // within the flood's 20 s, though the resolver may first wait out `REQUEST_TIMEOUT`
        // (10 s) on member 3, which never answers.
        let fetch = sim.sync(1).expect("member 1").fetch;
        let mut asked = fetch
            .request(Key::Blocks { top: 1, count: 1 })
            .expect("the request");
        let reply = futures::future::select(
            Box::pin(asked.next()),
            Box::pin(sim.context.sleep(Duration::from_secs(30))),
        );
        let futures::future::Either::Left((Some(reply), _)) = reply.await else {
            unreachable!("member 1's sync request was not served within 30 s")
        };
        assert!(
            flooding_sync.load(std::sync::atomic::Ordering::Relaxed),
            "member 1's sync request was served only after the flood"
        );
        let blocks = <Blocks as commonware_codec::DecodeExt<()>>::decode(reply.value.clone())
            .expect("a blocks reply");
        assert_eq!(blocks.0.len(), 1);
        reply.accept();
        drop(asked);
        // An honest client: a first send, and proof requests to member 0.
        let first = sim.spare_transfer(0, true);
        sim.submit(&first).await;
        let mut asking = ingress::register(&sim.ingress, &ingress::clients()[3]).await;
        let mut proofs = 0;
        for id in 0..40u32 {
            let to = Recipients::One(honest[0].clone());
            let _ = asking.proofs.0.send(to, state_request(&sim, id), false);
            sim.context.sleep(Duration::from_millis(250)).await;
            while let Some(Ok((_, reply))) = futures::FutureExt::now_or_never(
                commonware_p2p::Receiver::recv(&mut asking.proofs.1),
            ) {
                let reply = frame::Reply::decode(reply.as_ref(), Kind::State).expect("a reply");
                if matches!(reply.status, Status::Proof { .. }) {
                    proofs += 1;
                }
            }
        }
        until_spare_nonce(&sim, 1, Duration::from_secs(20)).await;
        let sent = flood.await.expect("the flood");
        reader.abort();
        let replied = [0, 1].map(|i| replied[i].load(std::sync::atomic::Ordering::Relaxed));
        // The members served the flood's valid requests of both kinds. At most `SERVES_MAX` at
        // once holds by construction (`Permit::take`) and `serve_tests` (D-2).
        assert!(sent.2 > 0, "the sync flood sent nothing");
        assert!(
            replied[0] > 0 && replied[1] > 0,
            "the flooder's valid requests were not served: (State, Blocks) {replied:?}"
        );
        // The floods went out: the consensus frames until the members blocked member 3 for a
        // frame that passed its channel's limit and failed to decode (T6).
        assert!(
            sent.0 > 0 && sent.1 > 0 && sent.2 > 0,
            "the floods sent nothing: {sent:?}"
        );
        // Its consensus frames arrived: the members block member 3 for its malformed vote (T6).
        let blocked = blockers(&sim.oracle, &sim.validators.keys[3]).await.len();
        assert!(blocked > 0, "no member blocked the flooding member");
        let report = sim.finish(from, Duration::from_secs(2)).await;
        println!(
            "m1_flooded_peer: frames sent (consensus, ingress, sync) {sent:?}; the flooder's \
             (State, Blocks) requests answered {replied:?}; spare nonce {}; {proofs} of 40 proof \
             requests answered with a proof\n{report}",
            spare_nonce(&sim, 0).await
        );
        assert!(
            report.final_blocks > 0,
            "the chain stopped finalizing:\n{report}"
        );
        assert!(
            proofs >= 20,
            "only {proofs} of 40 proof requests answered with a proof"
        );
    });
}
