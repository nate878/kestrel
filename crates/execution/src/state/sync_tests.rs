//! Y1: state sync from peers' offers, checked against the header's `state_root`; a faulty
//! peer is dropped and the next tried, never treated as corruption; wallet-trust T9 (c).

use super::{
    sync::{self, check_floor, check_offer},
    sync_fixtures::*,
    tests::*,
    window, *,
};
use commonware_runtime::{Clock as _, Spawner as _, Supervisor as _};
use commonware_storage::{
    merkle::Location, qmdb::any::ordered::variable::Operation, translator::EightCap,
};
use core::ops::Range;

/// T9 (c): a node synced from a peer's state holds the same root, the same values, and the
/// same roots as the reference while both apply the next blocks.
#[test]
fn synced_state_matches_reference() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 20).await);
        assert!(peer.offer.range.start > 0, "the peer's floor has moved");
        let (mut synced, dropped) = sync_from(&ctx, "synced", &header_root, vec![peer])
            .await
            .unwrap();
        assert!(dropped.is_empty());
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
        // The synced directory now opens like any other.
        drop(synced);
        assert!(
            TestState::open(ctx.child("reopen"), &layout("synced"))
                .await
                .is_ok()
        );
    });
}

/// Y1.1: r must be the header's: an offer of another state is refused before any fetch.
#[test]
fn sync_rejects_root_not_in_header() {
    run(|ctx| async move {
        let (peer, _) = honest(peer_state(&ctx, "peer", 8).await);
        let (_, other_root) = honest(peer_state(&ctx, "other", 9).await);
        let result = sync_from(&ctx, "synced", &other_root, vec![peer]).await;
        let Err(SyncError::Failed(dropped)) = result else {
            unreachable!("refused")
        };
        assert_eq!(dropped, vec![Reject::RootNotInHeader]);
    });
}

/// Y1.1: the witness must show that r commits to o: another state's ops root, or another
/// state's witness, is refused.
#[test]
fn sync_rejects_bad_witness() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 8).await);
        let (other, _) = honest(peer_state(&ctx, "other", 9).await);
        let source = peer.source.clone();
        let mut wrong_ops_root = clone_peer(&peer, source.clone());
        wrong_ops_root.offer.ops_root = other.offer.ops_root;
        let mut wrong_witness = clone_peer(&peer, source);
        wrong_witness.offer.witness = other.offer.witness.clone();
        let Err(SyncError::Failed(dropped)) = sync_from(
            &ctx,
            "synced",
            &header_root,
            vec![wrong_ops_root, wrong_witness],
        )
        .await
        else {
            unreachable!("refused")
        };
        assert_eq!(dropped, vec![Reject::BadWitness, Reject::BadWitness]);
    });
}

/// Y1.2: s must start a bitmap chunk, and [s, e) must not be empty.
#[test]
fn sync_rejects_unaligned_start() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 8).await);
        let mut offer = peer.offer.clone();
        for range in [offer.range.start + 1..offer.range.end, 0..0, 256..256] {
            offer.range = range;
            assert_eq!(check_offer(&offer, &header_root), Err(Reject::BadRange));
        }
        let mut peer = peer;
        peer.offer.range.start += CHUNK_OPS / 2;
        let Err(SyncError::Failed(dropped)) =
            sync_from(&ctx, "synced", &header_root, vec![peer]).await
        else {
            unreachable!("refused")
        };
        assert_eq!(dropped, vec![Reject::BadRange]);
    });
}

/// Y1.2: the operation at e − 1 must be a commit proved at exactly e leaves, with its floor
/// in [s, e).
#[test]
fn sync_rejects_last_commit() {
    run(|ctx| async move {
        let state = peer_state(&ctx, "peer", 12).await;
        let floor = *state.db.inactivity_floor();
        let (peer, header_root) = honest(state);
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
        // Through a peer: a proof at another leaf count; a changed commit, not proved against
        // o; s past the floor.
        let source = peer.source.clone();
        let cases: Vec<(Peer<Faulty>, &str)> = vec![
            (
                faulty(&ctx, clone_peer(&peer, source.clone()), Fault::LeafCount),
                "the proof's leaf count is not e",
            ),
            (
                faulty(&ctx, clone_peer(&peer, source.clone()), Fault::TamperCommit),
                "the proof does not verify against o",
            ),
        ];
        for (n, (peer, why)) in cases.into_iter().enumerate() {
            let Err(SyncError::Failed(dropped)) =
                sync_from(&ctx, &format!("synced{n}"), &header_root, vec![peer]).await
            else {
                unreachable!("refused")
            };
            assert_eq!(dropped, vec![Reject::LastCommit(why)], "case {n}");
        }
        let past_floor = (floor / CHUNK_OPS + 1) * CHUNK_OPS;
        assert!(past_floor < end);
        let peer = with_range(&peer, source, past_floor..end);
        let Err(SyncError::Failed(dropped)) =
            sync_from(&ctx, "synced_floor", &header_root, vec![peer]).await
        else {
            unreachable!("refused")
        };
        assert_eq!(dropped, vec![Reject::LastCommit("the floor is below s")]);
    });
}

/// Y1.3: a peer answering far-ahead requests at once with short valid batches, and the one at
/// the prefix only just before its timeout, cannot grow the buffer past the caps; the sync
/// still completes.
#[test]
fn sync_fetch_window_bounded() {
    run(|ctx| async move {
        let (peer, header_root) = honest(chain_state(&ctx, "peer", 70, true).await);
        let offer = peer.offer.clone();
        assert!(offer.range.end - offer.range.start > 2 * BUFFERED_OPS_MAX);
        let peer = faulty(&ctx, peer, Fault::Greedy);
        let window = window::Window::new(ctx.child("window"), peer.source, offer.range.start);
        let (db, (ops, bytes)) = sync::replay(
            ctx.child("sync"),
            &layout::<EightCap>("synced"),
            &offer,
            window,
        )
        .await
        .unwrap();
        assert!(ops <= BUFFERED_OPS_MAX, "{ops} operations buffered");
        assert!(bytes <= BUFFERED_BYTES_MAX, "{bytes} bytes buffered");
        assert!(ops > 0, "the peer did buffer ahead");
        assert_eq!(scheme1(&db.root()), header_root);
    });
}

/// Y1.4: a rebuilt database whose root is not r is discarded, and a later sync into the same
/// directory succeeds from an honest peer.
#[test]
fn sync_rejects_rebuilt_root_mismatch() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 8).await);
        let offer = peer.offer.clone();
        let source = peer.source.clone();
        let window = window::Window::new(ctx.child("window"), source.clone(), offer.range.start);
        let (db, _) = sync::replay(
            ctx.child("sync"),
            &layout::<EightCap>("synced"),
            &offer,
            window,
        )
        .await
        .unwrap();
        let wrong = Digest::from([3; 32]);
        assert!(matches!(
            sync::install(db, &wrong).await,
            Err(Reject::RootMismatch)
        ));
        let (state, _) = sync_from(
            &ctx,
            "synced",
            &header_root,
            vec![clone_peer(&peer, source)],
        )
        .await
        .unwrap();
        assert_eq!(state.root(), offer.root);
    });
}

/// A peer's bad data drops that peer, and the sync completes from the next: an invalid
/// operation proof, wrong pinned nodes, a peer that fails or stalls past its retries. None is
/// corruption.
#[test]
fn faulty_peers_dropped_and_next_tried() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 12).await);
        let source = peer.source.clone();
        let faults = [Fault::Tamper, Fault::BadPins, Fault::Fail, Fault::Stall];
        let mut peers: Vec<Peer<Faulty>> = faults
            .iter()
            .map(|&fault| faulty(&ctx, clone_peer(&peer, source.clone()), fault))
            .collect();
        peers.push(faulty(&ctx, clone_peer(&peer, source), Fault::Greedy));
        let (state, dropped) = sync_from(&ctx, "synced", &header_root, peers)
            .await
            .unwrap();
        assert_eq!(state.root(), peer.offer.root);
        assert_eq!(dropped.len(), 4);
        assert_eq!(dropped[0], Reject::Response("refused by CW's engine"));
        assert_eq!(dropped[1], Reject::Response("refused by CW's engine"));
        assert!(matches!(&dropped[2], Reject::Source(why) if why.contains("failed")));
        assert!(matches!(&dropped[3], Reject::Source(why) if why.contains("timed out")));
    });
}

/// A peer that fails or times out gets [`RETRIES_PER_PEER`] retries in all, then is dropped.
#[test]
fn peer_dropped_after_its_retries() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 8).await);
        let source = peer.source.clone();
        for (n, fault) in [Fault::Fail, Fault::Stall].into_iter().enumerate() {
            let bad = faulty(&ctx, clone_peer(&peer, source.clone()), fault);
            let calls = bad.source.clone();
            let started = ctx.current();
            let Err(SyncError::Failed(dropped)) =
                sync_from(&ctx, &format!("synced{n}"), &header_root, vec![bad]).await
            else {
                unreachable!("dropped")
            };
            assert!(matches!(dropped.as_slice(), [Reject::Source(_)]));
            let calls = calls.calls.load(std::sync::atomic::Ordering::Relaxed);
            assert_eq!(calls, u64::from(RETRIES_PER_PEER) + 1);
            if fault == Fault::Stall {
                let waited = ctx.current().duration_since(started).unwrap();
                assert_eq!(waited, REQUEST_TIMEOUT * (RETRIES_PER_PEER + 1));
            }
        }
    });
}

/// At most [`PEERS_MAX`] peers are tried; past them the sync fails and is reported.
#[test]
fn sync_fails_after_peer_limit() {
    run(|ctx| async move {
        let (peer, header_root) = honest(peer_state(&ctx, "peer", 8).await);
        let source = peer.source.clone();
        let mut peers: Vec<Peer<TestDb>> = (0..PEERS_MAX)
            .map(|_| with_range(&peer, source.clone(), 1..peer.offer.range.end))
            .collect();
        peers.push(clone_peer(&peer, source));
        let Err(SyncError::Failed(dropped)) = sync_from(&ctx, "synced", &header_root, peers).await
        else {
            unreachable!("failed")
        };
        assert_eq!(dropped, vec![Reject::BadRange; PEERS_MAX]);
    });
}

/// A sync stopped part-way resumes into the same directory from an honest peer.
#[test]
fn sync_resumes_after_interruption() {
    run(|ctx| async move {
        let (peer, header_root) = honest(chain_state(&ctx, "peer", 70, true).await);
        let source = peer.source.clone();
        let slow = faulty(&ctx, clone_peer(&peer, source.clone()), Fault::Slow);
        let interrupted = ctx.child("first").spawn({
            move |ctx| async move {
                sync_from(&ctx, "synced", &header_root, vec![slow])
                    .await
                    .map(|_| ())
            }
        });
        ctx.sleep(core::time::Duration::from_secs(16)).await;
        interrupted.abort();
        let first = interrupted.await;
        assert!(first.is_err(), "stopped part-way: {first:?}");
        let counted = faulty(&ctx, clone_peer(&peer, source), Fault::Count);
        let counter = counted.source.clone();
        let (state, dropped) = sync_from(&ctx, "synced", &header_root, vec![counted])
            .await
            .unwrap();
        assert!(dropped.is_empty());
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
