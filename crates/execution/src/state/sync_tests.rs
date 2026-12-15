//! Y1: state sync from an offer, checked against the header's `state_root`; a refused offer
//! ends the attempt and a refused response takes the source's next answer, never treated as
//! corruption; wallet-trust T9 (c).

use super::{
    sync::{self, check_floor, check_offer},
    sync_fixtures::*,
    tests::*,
    window, *,
};
use commonware_runtime::{Clock as _, Spawner as _, Supervisor as _};
use commonware_storage::{
    merkle::Location,
    qmdb::any::ordered::variable::Operation,
    qmdb::sync::{Request, Response, Source as _},
    translator::EightCap,
};
use commonware_utils::Probability;
use core::ops::Range;

/// T9 (c): a node synced from a peer's state holds the same root, the same values, and the
/// same roots as the reference while both apply the next blocks.
#[test]
fn synced_state_matches_reference() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 20).await).await;
        assert!(peer.offer.range.start > 0, "the peer's floor has moved");
        let mut synced = sync_from(&ctx, "synced", &header_root, peer).await.unwrap();
        let mut reference = peer_state(&ctx, "reference", 20).await;
        assert_eq!(scheme1(&synced.root()), header_root);
        for i in [0, 1, 999] {
            assert_eq!(
                synced.get(&key(i)).await.unwrap(),
                reference.get(&key(i)).await.unwrap()
            );
        }
        for n in 21..=24 {
            let batch = synced.stage(None, &big_block(n, false)).await.unwrap();
            synced = synced.apply(batch).await.unwrap();
            let batch = reference.stage(None, &big_block(n, false)).await.unwrap();
            reference = reference.apply(batch).await.unwrap();
            assert_eq!(synced.root(), reference.root(), "block {n}");
        }
        // Y1.4: the sync records no configuration ID, so the directory opens only once the
        // handover (Y5) records it.
        drop(synced);
        assert!(matches!(
            TestState::open(ctx.child("reopen"), &layout("synced")).await,
            Err(Error::ConfigIdMissing)
        ));
        TestState::record_id(ctx.child("id"), &layout::<EightCap>("synced"))
            .await
            .unwrap();
        assert!(
            TestState::open(ctx.child("reopen2"), &layout("synced"))
                .await
                .is_ok()
        );
    });
}

/// Y1.1: r must be the header's: an offer of another state is refused before any fetch.
#[test]
fn sync_rejects_root_not_in_header() {
    run(|ctx| async move {
        let (peer, _) = honest(peer_state(&ctx, "peer", 8).await).await;
        let (_, other_root) = honest(peer_state(&ctx, "other", 9).await).await;
        let result = sync_from(&ctx, "synced", &other_root, peer).await;
        let Err(SyncError::Refused(dropped)) = result else {
            unreachable!("refused")
        };
        assert_eq!(dropped, Reject::RootNotInHeader);
    });
}

/// Y1.1: the witness must show that r commits to o: another state's ops root, or another
/// state's witness, is refused.
#[test]
fn sync_rejects_bad_witness() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 8).await).await;
        let (other, _) = honest(peer_state(&ctx, "other", 9).await).await;
        let source = peer.source.clone();
        let mut wrong_ops_root = clone_peer(&peer, source.clone());
        wrong_ops_root.offer.ops_root = other.offer.ops_root;
        let mut wrong_witness = clone_peer(&peer, source);
        wrong_witness.offer.witness = other.offer.witness.clone();
        for (n, offer) in [wrong_ops_root, wrong_witness].into_iter().enumerate() {
            let Err(SyncError::Refused(dropped)) =
                sync_from(&ctx, &format!("synced{n}"), &header_root, offer).await
            else {
                unreachable!("refused")
            };
            assert_eq!(dropped, Reject::BadWitness);
        }
    });
}

/// Y1.2: s must start a bitmap chunk, and [s, e) must not be empty.
#[test]
fn sync_rejects_unaligned_start() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 8).await).await;
        let mut offer = peer.offer.clone();
        for range in [offer.range.start + 1..offer.range.end, 0..0, 256..256] {
            offer.range = range;
            assert_eq!(check_offer(&offer, &header_root), Err(Reject::BadRange));
        }
        let mut peer = peer;
        peer.offer.range.start += CHUNK_OPS / 2;
        let Err(SyncError::Refused(dropped)) = sync_from(&ctx, "synced", &header_root, peer).await
        else {
            unreachable!("refused")
        };
        assert_eq!(dropped, Reject::BadRange);
    });
}

/// Y1.2: the operation at e − 1 must be a commit proved at exactly e leaves, with its floor
/// in [s, e).
#[test]
fn sync_rejects_last_commit() {
    run(|ctx| async move {
        let state = peer_state(&ctx, "peer", 12).await;
        let floor = *state.db.inactivity_floor();
        let (peer, header_root) = honest(state).await;
        let Range { start, end } = peer.offer.range.clone();
        // Pure checks: not a commit; a floor below s; a floor at or past e.
        let update = Operation::Update(ordered_update(key(1), balance(1)));
        assert_eq!(
            check_floor(&update, start, end),
            Err(Reject::LastCommit("not a commit"))
        );
        let commit = |at: u64| Operation::Commit(None, Location::new(at));
        assert!(check_floor(&commit(floor), start, end).is_ok());
        assert_eq!(
            check_floor(&commit(start.saturating_sub(1)), start.max(1), end),
            Err(Reject::LastCommit("the floor is below s"))
        );
        assert_eq!(
            check_floor(&commit(end), start, end),
            Err(Reject::LastCommit("the floor is at or past e"))
        );
        // D-8: the offer proves its own last commit, checked before any request: a proof at
        // another leaf count; a changed commit, not proved against o; another size e' whose
        // proof is not against o. Each is the offer's fault, and nothing is fetched.
        let source = peer.source.clone();
        let mut leaves = clone_peer(&peer, source.clone());
        if let Response::Operations { proof, .. } = &mut leaves.offer.last {
            proof.leaves = Location::new(*proof.leaves + 1);
        }
        let mut changed = clone_peer(&peer, source.clone());
        if let Response::Operations { operations, .. } = &mut changed.offer.last
            && let Some(Operation::Commit(_, floor)) = operations.last_mut()
        {
            *floor = Location::new(**floor + 1);
        }
        let earlier = peer_state(&ctx, "earlier", 11).await;
        let mut other_size = clone_peer(&peer, source.clone());
        other_size.offer.range.end = *earlier.db.bounds().end;
        other_size.offer.last = earlier.offer().await.unwrap().last;
        let cases = [
            (leaves, "the proof's leaf count is not e"),
            (changed, "the proof does not verify against o"),
            (other_size, "the proof does not verify against o"),
        ];
        for (n, (peer, why)) in cases.into_iter().enumerate() {
            let counted = faulty(&ctx, peer, Fault::Count);
            let calls = counted.source.clone();
            let Err(SyncError::Refused(dropped)) =
                sync_from(&ctx, &format!("synced{n}"), &header_root, counted).await
            else {
                unreachable!("refused")
            };
            assert_eq!(dropped, Reject::LastCommit(why), "case {n}");
            assert_eq!(
                calls.calls.load(std::sync::atomic::Ordering::Relaxed),
                0,
                "case {n}"
            );
        }
        let past_floor = (floor / CHUNK_OPS + 1) * CHUNK_OPS;
        assert!(past_floor < end);
        let peer = with_range(&peer, source, past_floor..end);
        let Err(SyncError::Refused(dropped)) =
            sync_from(&ctx, "synced_floor", &header_root, peer).await
        else {
            unreachable!("refused")
        };
        assert_eq!(dropped, Reject::LastCommit("the floor is below s"));
    });
}

/// Y1.3: a peer answering short valid batches at once while it holds back what the engine
/// needs next (its tip request, or the boundary at s before any operation can be applied)
/// fills the window but never more than the caps; the sync still completes. The peer itself
/// measures what was fetched and not yet applicable.
#[test]
fn sync_fetch_window_bounded() {
    run(|ctx| async move {
        let (peer, header_root) = honest(chain_state(&ctx, "peer", 70, true).await).await;
        let range = peer.offer.range.end - peer.offer.range.start;
        assert!(range > 2 * BUFFERED_OPS_MAX);
        let source = peer.source.clone();
        for (n, fault) in [Fault::Greedy, Fault::GreedyBoundary]
            .into_iter()
            .enumerate()
        {
            let greedy = faulty(&ctx, clone_peer(&peer, source.clone()), fault);
            let measured = greedy.source.clone();
            let state = sync_from(&ctx, &format!("synced{n}"), &header_root, greedy)
                .await
                .unwrap();
            assert_eq!(state.root(), peer.offer.root);
            let (ops, bytes) = measured.peak();
            assert!(ops <= BUFFERED_OPS_MAX, "{ops} operations buffered");
            assert!(bytes <= BUFFERED_BYTES_MAX, "{bytes} bytes buffered");
            // Control: CW's sync straight from the same peer, without the window, buffers
            // past the cap, so the window held requests back.
            let greedy = faulty(&ctx, clone_peer(&peer, source.clone()), fault);
            let measured = greedy.source.clone();
            let layout = layout::<EightCap>(&format!("ungated{n}"));
            let config =
                sync::sync_config(ctx.child("ungated"), &layout, &peer.offer, greedy.source)
                    .unwrap();
            let _: TestDb = commonware_storage::qmdb::sync::sync(config).await.unwrap();
            let (ops, _) = measured.peak();
            assert!(ops > BUFFERED_OPS_MAX, "without the window: {ops}");
        }
    });
}

/// No operation encodes to more than [`OP_MAX`] bytes: the largest update and commit.
#[test]
fn op_max_bounds_every_operation() {
    use commonware_codec::EncodeSize as _;
    let value = vec![0xff; VALUE_MAX];
    let mut largest = ordered_update(Key::from([0xff; KEY_BYTES]), value.clone());
    largest.next_key = Key::from([0xfe; KEY_BYTES]);
    let update: Op = Operation::Update(largest);
    let commit: Op = Operation::Commit(Some(value), Location::new(u64::MAX >> 2));
    assert!(update.encode_size() <= OP_MAX, "{}", update.encode_size());
    assert!(commit.encode_size() <= OP_MAX, "{}", commit.encode_size());
}

/// Y1.4: a rebuilt database whose root is not r is discarded, and a later sync into the same
/// directory succeeds from an honest peer.
#[test]
fn sync_rejects_rebuilt_root_mismatch() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 8).await).await;
        let offer = peer.offer.clone();
        let source = peer.source.clone();
        let replay = async |prefix: &'static str| {
            let window = window::Window::new(source.clone(), offer.range.start, offer.ops_root);
            sync::replay(
                ctx.child("sync"),
                &layout::<EightCap>(prefix),
                &offer,
                window,
            )
            .await
            .unwrap()
        };
        let wrong = Digest::from([3; 32]);
        let db = replay("synced").await;
        assert!(matches!(
            sync::install(db, &wrong).await,
            Err(sync::Failure::Peer(Reject::RootMismatch))
        ));
        // A failure to remove it is the node's, not the peer's.
        let db = replay("cleanup").await;
        ctx.storage_fault_config().write().remove_rate = Some(always());
        let failed = sync::install(db, &wrong).await;
        *ctx.storage_fault_config().write() = Default::default();
        assert!(matches!(failed, Err(sync::Failure::Local(_))));
        let state = sync_from(&ctx, "synced", &header_root, clone_peer(&peer, source))
            .await
            .unwrap();
        assert_eq!(state.root(), offer.root);
    });
}

/// A source's bad data, with no feedback to judge it, ends the attempt: an invalid operation
/// proof, wrong pinned nodes, a failed request, a batch longer than asked, a response of the
/// wrong kind. None is corruption. (Timeouts and retries are the node's resolver's.)
#[test]
fn faulty_sources_end_the_attempt() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 12).await).await;
        let source = peer.source.clone();
        let cases = [
            (
                Fault::Tamper,
                Reject::Response("the proof does not verify against o"),
            ),
            (
                Fault::BadPins,
                Reject::Response("the proof does not verify against o"),
            ),
            (
                Fault::LongBatch,
                Reject::Response("more operations than asked"),
            ),
            (
                Fault::WrongKind,
                Reject::Response("the wrong kind of response"),
            ),
        ];
        for (n, (fault, why)) in cases.into_iter().enumerate() {
            let bad = faulty(&ctx, clone_peer(&peer, source.clone()), fault);
            let Err(SyncError::Refused(dropped)) =
                sync_from(&ctx, &format!("synced{n}"), &header_root, bad).await
            else {
                unreachable!("refused")
            };
            assert_eq!(dropped, why, "{fault:?}");
        }
        let failing = faulty(&ctx, clone_peer(&peer, source), Fault::Fail);
        let Err(SyncError::Refused(Reject::Source(why))) =
            sync_from(&ctx, "synced_fail", &header_root, failing).await
        else {
            unreachable!("refused")
        };
        assert!(why.contains("failed"));
    });
}

/// Y1.3 with D-1: the window checks every candidate itself, proof included, and records only
/// the one it returns, which carries no feedback: a rejected full batch never counts, and its
/// shorter replacement is what the prefix advances by.
#[test]
fn window_records_only_verified_candidates() {
    run(|ctx| async move {
        let (peer, _) = honest(peer_state(&ctx, "peer", 12).await).await;
        let offer = peer.offer.clone();
        let bad = faulty_then_honest(&ctx, peer, Fault::TamperThenShort);
        let window = window::Window::new(bad.source.clone(), offer.range.start, offer.ops_root);
        let request = Request::Operations {
            size: Location::new(offer.range.end),
            start: Location::new(offer.range.start),
            max_ops: commonware_utils::NZU64!(FETCH_BATCH),
        };
        let (response, feedback) = window.serve(request).await.unwrap();
        assert!(
            feedback.is_none(),
            "the engine sees only a checked candidate"
        );
        let Response::Operations { operations, .. } = &response else {
            unreachable!("an operations response")
        };
        assert_eq!(operations.len(), 8);
        assert_eq!(window.prefix(), offer.range.start + 8);
    });
}

/// D-1: with feedback, as the node's resolver gives, a refused response is rejected and the
/// source's next answer taken (another peer's), so the sync completes: the window's own checks
/// (a batch longer than asked, the wrong kind, an invalid operation proof, wrong pinned nodes),
/// including a replacement shorter than the rejected candidate.
#[test]
fn rejected_response_takes_the_next_candidate() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 12).await).await;
        let source = peer.source.clone();
        let faults = [
            Fault::LongBatch,
            Fault::WrongKind,
            Fault::Tamper,
            Fault::BadPins,
            Fault::TamperThenShort,
        ];
        for (n, fault) in faults.into_iter().enumerate() {
            let bad = faulty_then_honest(&ctx, clone_peer(&peer, source.clone()), fault);
            let verdicts = bad.source.clone();
            let state = sync_from(&ctx, &format!("synced{n}"), &header_root, bad)
                .await
                .unwrap();
            assert_eq!(state.root(), peer.offer.root, "{fault:?}");
            let receivers = core::mem::take(&mut *verdicts.verdicts.lock().unwrap());
            let mut refused = 0;
            for receiver in receivers {
                if receiver.await == Ok(false) {
                    refused += 1;
                }
            }
            assert!(refused > 0, "{fault:?}: nothing was rejected");
        }
    });
}

/// A sync stopped part-way resumes into the same directory from an honest peer.
#[test]
fn sync_resumes_after_interruption() {
    run(|ctx| async move {
        let (peer, header_root) = honest(chain_state(&ctx, "peer", 70, true).await).await;
        let source = peer.source.clone();
        let slow = faulty(&ctx, clone_peer(&peer, source.clone()), Fault::Slow);
        let interrupted = ctx.child("first").spawn({
            move |ctx| async move {
                sync_from(&ctx, "synced", &header_root, slow)
                    .await
                    .map(|_| ())
            }
        });
        // About 100 slow requests of `FETCH_BATCH` operations: past CW's undurable tail.
        ctx.sleep(core::time::Duration::from_secs(128)).await;
        interrupted.abort();
        let first = interrupted.await;
        assert!(first.is_err(), "stopped part-way: {first:?}");
        // Without the configuration ID, the half-synced directory does not open as state.
        assert!(matches!(
            TestState::open(ctx.child("open"), &layout("synced")).await,
            Err(Error::ConfigIdMissing)
        ));
        let counted = faulty(&ctx, clone_peer(&peer, source), Fault::Count);
        let counter = counted.source.clone();
        let state = sync_from(&ctx, "synced", &header_root, counted)
            .await
            .unwrap();
        assert_eq!(state.root(), peer.offer.root);
        // What the first sync fetched is reused: the second fetches less than the range.
        let served = counter.served.load(std::sync::atomic::Ordering::Relaxed);
        let range = peer.offer.range.end - peer.offer.range.start;
        assert!(
            served < range,
            "{served} of {range} operations fetched again"
        );
    });
}

/// Y1.5: the next peer reuses what a dropped peer left in the sync's journal when its range
/// starts at the same s; with another s it still completes (CW may then fetch again).
#[test]
fn next_peer_resumes_verified_progress() {
    run(|ctx| async move {
        let (peer, header_root) = honest(chain_state(&ctx, "peer", 70, true).await).await;
        let source = peer.source.clone();
        let range = peer.offer.range.clone();
        // The peer's database is not pruned, so it also serves from a chunk earlier.
        let earlier = range
            .start
            .checked_sub(CHUNK_OPS)
            .expect("s is past the first chunk");
        for (n, start) in [range.start, earlier].into_iter().enumerate() {
            let quits = faulty(
                &ctx,
                clone_peer(&peer, source.clone()),
                Fault::FailAfter(160),
            );
            let next = with_range(&peer, source.clone(), start..range.end);
            let counted = faulty(&ctx, next, Fault::Count);
            let counter = counted.source.clone();
            let prefix = format!("synced{n}");
            let quitter = sync_from(&ctx, &prefix, &header_root, quits).await;
            assert!(matches!(quitter, Err(SyncError::Refused(_))));
            let state = sync_from(&ctx, &prefix, &header_root, counted)
                .await
                .unwrap();
            assert_eq!(state.root(), peer.offer.root);
            let served = counter.served.load(std::sync::atomic::Ordering::Relaxed);
            if start == range.start {
                assert!(served < range.end - start, "{served} fetched again");
            }
        }
    });
}

/// A local storage failure during a sync is the node's: it stops the sync as a state error,
/// never as a dropped peer.
#[test]
fn local_storage_error_stops_sync() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 8).await).await;
        ctx.storage_fault_config().write().sync_rate = Some(always());
        let result = sync_from(&ctx, "synced", &header_root, peer).await;
        *ctx.storage_fault_config().write() = Default::default();
        assert!(
            matches!(result, Err(SyncError::State(Error::Qmdb { .. }))),
            "{:?}",
            result.err()
        );
    });
}

fn always() -> Probability {
    Probability::new(1, 1).unwrap()
}

/// Y1.5: a CW engine error is the offer's fault only where it judged the offer (its range is
/// not a valid target); every other failure, a rebuilt root that is not o and a response the
/// source passed but the engine refused among them, stops the sync locally.
#[test]
fn engine_invariant_failures_are_local() {
    use commonware_storage::qmdb::sync::EngineError;
    let digest = |b: u8| commonware_cryptography::sha256::Digest::from([b; 32]);
    let local = [
        EngineError::RootMismatch {
            expected: digest(1),
            actual: digest(2),
        },
        EngineError::InvalidState,
        EngineError::SyncStalled,
        EngineError::SyncTargetRootUnchanged,
        EngineError::FinishChannelClosed,
    ];
    for e in local {
        assert!(matches!(sync::engine_failure(e), sync::Failure::Local(_)));
    }
    // The source ran CW's own check before the engine saw the response, so a disagreement is
    // local (D-9's refinement).
    assert!(matches!(
        sync::engine_failure(EngineError::InvalidResponse),
        sync::Failure::Local(_)
    ));
    assert!(matches!(
        sync::engine_failure(EngineError::InvalidTarget {
            bounds: commonware_utils::range::NonEmptyRange::new(Location::new(0)..Location::new(1))
                .unwrap(),
        }),
        sync::Failure::Peer(Reject::BadRange)
    ));
}
