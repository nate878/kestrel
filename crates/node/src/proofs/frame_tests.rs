//! P2 and P5 on frames: what ingress drops and answers before any lookup, and the reply frame
//! the wallet takes (wallet-trust, Proof request and reply).

use super::{tests::*, *};
use commonware_runtime::{Spawner as _, Supervisor as _};
use kestrel_protocol::header::{Header, block_digest};
use kestrel_wallet::{
    frame::{self, AnchorRef, Answer, Bundle, Digest, Kind, Outstanding, Query, Status},
    proof::ReceiptProof,
};
use std::sync::atomic::Ordering;

fn request(id: u32, held: Digest, query: Query) -> frame::Request {
    frame::Request { id, held, query }
}

fn receipt(height: u64, index: u32) -> Query {
    Query::Receipt { height, index }
}

/// The test chain's anchors are not terminal: no committee record.
fn certified(header: &Header) -> Certified {
    Certified {
        finalization: header.digest.0.repeat(3),
        committee: None,
    }
}

/// Queues `bytes` and awaits its job's answer.
async fn queued(ingress: &Ingress<Ctx>, bytes: &[u8]) -> (Pending, Reply) {
    let Received::Queued(mut pending) = ingress.receive(bytes, 0) else {
        unreachable!("queued")
    };
    let reply = pending.answer().await.unwrap();
    (pending, reply)
}

/// The 6-byte answer `ingress` gives a frame at once.
fn answered(received: Received) -> frame::Reply {
    let Received::Answer(bytes) = received else {
        unreachable!("answered at once: {received:?}")
    };
    assert_eq!(bytes.len(), 6);
    frame::Reply::decode(&bytes, Kind::State).unwrap()
}

/// A frame with no `id` to answer is dropped unanswered: shorter than 5 bytes, another
/// version, or over the frame bound.
#[test]
fn short_or_foreign_frame_dropped() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(4)).await;
        let store = shared(&ctx, &blocks, 4).await;
        let (_service, ingress) = service(&ctx, &store).await;
        let bytes = request(7, Digest::from([0; 32]), receipt(4, 0)).encode();
        for len in 0..5 {
            assert!(matches!(
                ingress.receive(&bytes[..len], 0),
                Received::Dropped
            ));
        }
        let mut foreign = bytes.clone();
        foreign[0] = 0x02;
        assert!(matches!(ingress.receive(&foreign, 0), Received::Dropped));
        let mut long = bytes;
        long.resize(FRAME_MAX + 1, 0);
        assert!(matches!(ingress.receive(&long, 0), Received::Dropped));
    });
}

/// Every other malformed frame is answered `invalid` with its `id`, and an out-of-range
/// height `expired`, at once: neither takes a queue slot nor touches the store (held by a
/// commit here).
#[test]
fn invalid_request_rejected_before_queue() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let held = store.write().await;
        let state = request(
            3,
            Digest::from([0; 32]),
            Query::State {
                account: account(1),
            },
        );
        let mut malformed = vec![state.encode()[..69].to_vec(), state.encode()[..5].to_vec()];
        let mut unknown = state.encode();
        unknown[37] = 9;
        malformed.push(unknown);
        let mut longer = request(3, Digest::from([0; 32]), receipt(6, 0)).encode();
        longer.push(0);
        malformed.push(longer);
        for bytes in malformed {
            let reply = answered(ingress.receive(&bytes, 0));
            assert_eq!((reply.id, reply.status), (3, Status::Invalid));
        }
        let above = request(4, Digest::from([0; 32]), receipt(7, 0)).encode();
        let reply = answered(ingress.receive(&above, 0));
        assert_eq!((reply.id, reply.status), (4, Status::Expired));
        let valid = request(5, Digest::from([0; 32]), receipt(6, 0)).encode();
        let queued: Vec<_> = (0..QUEUE)
            .map(|_| match ingress.receive(&valid, 0) {
                Received::Queued(pending) => pending,
                other => unreachable!("queued: {other:?}"),
            })
            .collect();
        drop(held);
        let _running = ctx.child("service").spawn(|_| service.run());
        for mut pending in queued {
            assert!(pending.answer().await.is_some());
        }
    });
}

/// The bundle is left out only when the request named the anchor this proof uses; the
/// wallet then takes the reply only as that anchor. Otherwise it is always sent, with its
/// committee record exactly when the anchor is terminal.
#[test]
fn bundle_omitted_only_for_named_anchor() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let _running = ctx.child("service").spawn(|_| service.run());
        let tip = published(&store).await.tip().header;
        let mut wallet = Outstanding::default();
        for (id, held) in [
            (1, tip.digest),
            (2, Digest::from([0; 32])),
            (3, block_digest(&blocks[5].header)),
        ] {
            let sent = request(id, held, receipt(3, 1));
            let bytes = wallet.send(9u8, sent).unwrap();
            let Received::Queued(mut pending) = ingress.receive(&bytes, 0) else {
                unreachable!("queued")
            };
            let reply = pending.answer().await.unwrap();
            let Reply::Proof { anchor, .. } = &reply else {
                unreachable!("a proof")
            };
            let anchor = anchor.clone();
            let frame = ingress.reply_frame(pending, reply, certified).unwrap();
            let frame::Received::Answered(_, Ok(Answer::Receipt { proof, anchor: got })) =
                wallet.receive(&9, &frame)
            else {
                unreachable!("the wallet takes the reply")
            };
            let expected = if held == tip.digest {
                AnchorRef::Held(tip.digest)
            } else {
                let Certified {
                    finalization,
                    committee,
                } = certified(&tip);
                AnchorRef::Sent(Bundle {
                    header: anchor,
                    committee,
                    finalization,
                })
            };
            assert_eq!(got, expected, "request {id}");
            let receipt = ReceiptProof::verify(&proof, &tip, 3, 1).unwrap().receipt;
            assert_eq!(receipt, blocks[3].receipts[1]);
        }
    });
}

/// Statuses pass through with the request's own `id`.
#[test]
fn status_replies_keep_their_id() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let _running = ctx.child("service").spawn(|_| service.run());
        for id in [11, 12] {
            let past = request(id, Digest::from([0; 32]), receipt(6, 99)).encode();
            let (pending, reply) = queued(&ingress, &past).await;
            assert_eq!(reply, Reply::Invalid);
            let bytes = ingress.reply_frame(pending, reply, certified).unwrap();
            let decoded = frame::Reply::decode(&bytes, Kind::Receipt).unwrap();
            assert_eq!((decoded.id, decoded.status), (id, Status::Invalid));
        }
    });
}

/// Serving disabled while a reply is assembled (here, during its anchor's lookup) turns the
/// proof into `busy`: the flag is checked again just before sending (P5).
#[test]
fn disabled_during_assembly_answers_busy() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let _running = ctx.child("service").spawn(|_| service.run());
        let bytes = request(5, Digest::from([0; 32]), receipt(6, 0)).encode();
        let (pending, reply) = queued(&ingress, &bytes).await;
        assert!(matches!(reply, Reply::Proof { .. }));
        let disabling = |header: &Header| {
            ingress.disabled.store(true, Ordering::Release);
            certified(header)
        };
        let bytes = ingress.reply_frame(pending, reply, disabling).unwrap();
        let decoded = frame::Reply::decode(&bytes, Kind::Receipt).unwrap();
        assert_eq!((decoded.id, decoded.status), (5, Status::Busy));
    });
}

/// A status ready before serving is disabled is still sent as `busy` (P5).
#[test]
fn disabled_after_status_answers_busy() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let _running = ctx.child("service").spawn(|_| service.run());
        let past = request(13, Digest::from([0; 32]), receipt(6, 99)).encode();
        let (pending, reply) = queued(&ingress, &past).await;
        assert_eq!(reply, Reply::Invalid);
        ingress.disabled.store(true, Ordering::Release);
        let bytes = ingress.reply_frame(pending, reply, certified).unwrap();
        let decoded = frame::Reply::decode(&bytes, Kind::Receipt).unwrap();
        assert_eq!((decoded.id, decoded.status), (13, Status::Busy));
    });
}

/// The proof reply for `bytes`, its anchor made terminal.
async fn terminal_reply(ingress: &Ingress<Ctx>, bytes: &[u8]) -> (Pending, Reply) {
    let (pending, reply) = queued(ingress, bytes).await;
    let Reply::Proof { mut anchor, proof } = reply else {
        unreachable!("a proof")
    };
    anchor[217..249].copy_from_slice(&[0xc0; 32]);
    (pending, Reply::Proof { anchor, proof })
}

/// A terminal anchor's bundle must carry its committee record, and any other anchor's must
/// not; a mismatch is the node's own inconsistency: nothing is sent and serving is disabled
/// (P5). Genesis commits to a committee but is not terminal: the wallet pins it.
#[test]
fn committee_record_only_for_terminal_anchor() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let tip = published(&store).await.tip().header;
        let next = Digest::from([0xc0; 32]);
        assert!(!frames::terminal(&tip));
        assert!(frames::terminal(&Header {
            next_committee: next,
            ..tip
        }));
        assert!(!frames::terminal(&Header {
            height: 0,
            next_committee: next,
            ..tip
        }));
        let record = vec![0xc1; 19 + 1_354 * 4];
        let with_record = |header: &Header| Certified {
            committee: Some(record.clone()),
            ..certified(header)
        };
        let bytes = request(1, Digest::from([0; 32]), receipt(6, 0)).encode();
        // A terminal anchor is sent with its record.
        let (service, ingress) = service(&ctx, &store).await;
        let _running = ctx.child("service").spawn(|_| service.run());
        let (pending, reply) = terminal_reply(&ingress, &bytes).await;
        let sent = ingress.reply_frame(pending, reply, with_record).unwrap();
        let frame::Status::Proof {
            bundle: Some(bundle),
            ..
        } = frame::Reply::decode(&sent, Kind::Receipt).unwrap().status
        else {
            unreachable!("a proof with its bundle")
        };
        assert_eq!(bundle.committee, Some(record.clone()));
        // A terminal anchor without its record, or another anchor with one, sends nothing
        // and disables serving.
        let (pending, reply) = terminal_reply(&ingress, &bytes).await;
        assert_eq!(ingress.reply_frame(pending, reply, certified), None);
        assert_eq!(answered(ingress.receive(&bytes, 0)).status, Status::Busy);
        let (second, ingress) = super::tests::service(&ctx, &store).await;
        let _running = ctx.child("second").spawn(|_| second.run());
        let (pending, reply) = queued(&ingress, &bytes).await;
        assert_eq!(ingress.reply_frame(pending, reply, with_record), None);
        assert_eq!(answered(ingress.receive(&bytes, 0)).status, Status::Busy);
    });
}

/// A reply over B1's bound is not sent, and disables proof serving with an alarm (P5).
#[test]
fn oversized_reply_disables_proof_service() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let _running = ctx.child("service").spawn(|_| service.run());
        let bytes = request(1, Digest::from([0; 32]), receipt(6, 0)).encode();
        let Received::Queued(mut pending) = ingress.receive(&bytes, 0) else {
            unreachable!("queued")
        };
        let reply = pending.answer().await.unwrap();
        let Received::Queued(mut next) = ingress.receive(&bytes, 0) else {
            unreachable!("queued")
        };
        let oversized = |_: &Header| Certified {
            finalization: vec![0; frame::FINALIZATION_MAX + 1],
            committee: None,
        };
        assert_eq!(ingress.reply_frame(pending, reply, oversized), None);
        let answer = answered(ingress.receive(&bytes, 0));
        assert_eq!(answer.status, Status::Busy);
        let reply = next.answer().await.unwrap();
        let bytes = ingress.reply_frame(next, reply, certified).unwrap();
        let decoded = frame::Reply::decode(&bytes, Kind::Receipt).unwrap();
        assert_eq!(decoded.status, Status::Busy);
    });
}
