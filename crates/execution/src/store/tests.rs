//! Tests for storage spec G1–G3, Q4 and M2.

pub(super) use super::testing::*;
use super::*;
use crate::state::scheme1;
use commonware_runtime::Supervisor as _;

/// `block` with header bytes `at..at + 32` replaced.
fn tamper(block: &Block, at: usize) -> Block {
    let mut b = block.clone();
    b.header[at] ^= 1;
    b
}

// ---- G1: the certification gate ----

/// Certification fails on any bad root, value, header or parent, and writes nothing.
#[test]
fn certify_rejects_and_writes_nothing() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(3)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        // A body other than the one the header's roots commit to; and one with a value off its
        // bounds.
        let mut body = blocks[1].clone();
        body.changes.insert(key(7), Some(b"v".to_vec()));
        let mut bad_value = blocks[1].clone();
        bad_value.changes.insert(key(7), Some(Vec::new()));
        // A value past its bound is refused before the codec sizes or hashes the body: CW's
        // `encode_size` panics on a length over `u32::MAX` (Limits).
        let mut long_value = blocks[1].clone();
        long_value
            .changes
            .insert(key(7), Some(vec![1; crate::state::VALUE_MAX + 1]));
        let mut too_short = blocks[1].clone();
        too_short.header.truncate(HEADER_PREFIX - 1);
        // Height 3 on genesis.
        let mut high = blocks[1].clone();
        high.header[40] = 3;
        let cases = [
            (tamper(&blocks[1], 153), "state root"),
            (tamper(&blocks[1], 121), "receipts root"),
            (tamper(&blocks[1], 185), "history root"),
            (tamper(&blocks[1], 57), "parent"),
            (body, "body"),
            (bad_value, "value"),
            (long_value, "long value"),
            (too_short, "header"),
            (high, "height"),
            (blocks[2].clone(), "parent not certified"),
        ];
        let wal = store.wal.newest();
        let mut store = store;
        for (block, what) in cases {
            let (s, verdict) = store
                .certify_executed(block.clone(), Vec::new())
                .await
                .unwrap();
            store = s;
            let ok = matches!(
                (what, verdict),
                ("state root", Err(Reject::StateRoot))
                    | ("receipts root", Err(Reject::ReceiptsRoot))
                    | ("history root", Err(Reject::HistoryRoot))
                    | ("parent", Err(Reject::ForeignBranch))
                    | (
                        "parent not certified",
                        Err(Reject::MissingAncestry { from: 1 })
                    )
                    | ("body", Err(Reject::StateRoot))
                    | ("value", Err(Reject::Changes(_)))
                    | ("long value", Err(Reject::Changes(_)))
                    | ("header", Err(Reject::HeaderLength(_)))
                    | ("height", Err(Reject::Height))
            );
            assert!(ok, "{what}");
            // Nothing was recorded, in memory or on disk.
            assert!(store.pending_blocks().is_empty(), "{what}");
            assert_eq!(store.wal.newest(), wal, "{what}");
            assert_eq!(tip_height(&store), 0, "{what}");
        }
        // Rejections changed nothing: the good block still certifies.
        let store = extend(store, &blocks[1..2]).await;
        assert_eq!(tip_height(&store), 1);
    });
}

/// Certification succeeds once the block is executed and its roots checked, with every sync
/// failing: it writes nothing (G1).
#[test]
fn certify_waits_for_execution() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        ctx.storage_fault_config().write().sync_rate = Some(commonware_utils::probability!(1.0));
        let store = certify_all(store, &blocks[1..]).await;
        assert_eq!(
            store.pending_blocks(),
            vec![(1, digest(&blocks[1])), (2, digest(&blocks[2]))]
        );
        assert_eq!(tip_height(&store), 0);
    });
}

/// A certified block leaves no WAL entry and nothing that survives a restart; it is written
/// only when it commits (G1, G2 step 1).
#[test]
fn certify_writes_nothing_durable() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(3)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let store = certify_all(store, &blocks[1..]).await;
        assert_eq!(store.wal.newest(), Some(0));
        drop(store);
        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        assert_eq!(tip_height(&store), 0);
        assert!(store.pending_blocks().is_empty());
        assert_eq!(store.wal.newest(), Some(0));
        let store = deliver(store, &blocks[1]).await;
        assert_eq!(store.wal.newest(), Some(1));
    });
}

// ---- G2: finalized application in parent order ----

/// A block delivered ahead of its parent is refused as a gap and changes nothing; delivered in
/// height order, each commits on its parent (G2, G5).
#[test]
fn apply_in_parent_order() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(5)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let mut store = certify_all(store, &blocks[1..]).await;
        for i in [3, 5, 2] {
            let (s, verdict) = store.deliver_executed(blocks[i].clone()).await.unwrap();
            store = s;
            assert!(matches!(verdict, Err(Reject::Height)), "{i}");
            assert_eq!(tip_height(&store), 0, "after delivering {i}");
        }
        for b in &blocks[1..] {
            store = deliver(store, b).await;
        }
        assert_eq!(
            scheme1(&store.state().root()),
            header(&blocks[5]).state_root
        );
        assert_eq!(store.history().leaves(), 6);
    });
}

/// Committing a block applies its own batch, never a descendant's, though the descendant's is
/// staged on it; committing a sibling drops the other branch's states (Q3).
#[test]
fn never_apply_descendant_batch() {
    run(|ctx| async move {
        // genesis ← 1a ← 2a, genesis ← 1b ← 2b.
        let specs = [(0, 0), (0, 1), (1, 2), (0, 1_001), (3, 1_002)];
        let blocks = build(&ctx, "ref", &specs).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let store = certify_all(store, &blocks[1..]).await;
        let store = deliver(store, &blocks[3]).await;
        assert_eq!(
            scheme1(&store.state().root()),
            header(&blocks[3]).state_root
        );
        assert_eq!(store.history().leaves(), 2);
        // 1a and 2a are stale: dropped, and 2a is now a foreign branch.
        assert_eq!(store.pending_blocks(), vec![(2, digest(&blocks[4]))]);
        let (store, verdict) = store
            .certify_executed(blocks[2].clone(), Vec::new())
            .await
            .unwrap();
        assert!(matches!(verdict, Err(Reject::ForeignBranch)));
        let store = deliver(store, &blocks[4]).await;
        assert_eq!(
            scheme1(&store.state().root()),
            header(&blocks[4]).state_root
        );
    });
}

/// During G2's steps readers stay on the published view of h − 1 (G2, G3).
#[test]
fn readers_stay_on_published_view() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(1)).await;
        let points = [
            (Point::AfterWal, "a"),
            (Point::AfterBoundary, "b"),
            (Point::AfterHistory, "c"),
            (Point::AfterState, "d"),
        ];
        for (point, prefix) in points {
            let store =
                TestStore::create_executed(ctx.child(prefix), &layout(prefix), blocks[0].clone())
                    .await
                    .unwrap();
            let mut store = certify(store, &blocks[1]).await;
            let reader = store.published();
            store.hooks.stop = Some(point);
            assert!(matches!(
                store.deliver_executed(blocks[1].clone()).await,
                Err(Error::Stopped(p)) if p == point
            ));
            assert_eq!(reader.tip().header, header(&blocks[0]), "{point:?}");
        }
    });
}

/// The tip moves only after both stores commit, then to the committed block, and never back.
#[test]
fn tip_published_after_commit() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let reader = store.published();
        assert_eq!(reader.tip().header, header(&blocks[0]));
        let mut store = certify(store, &blocks[1]).await;
        store.hooks.stop = Some(Point::AfterPublish);
        assert!(store.deliver_executed(blocks[1].clone()).await.is_err());
        assert_eq!(reader.tip().header, header(&blocks[1]));

        let store =
            TestStore::create_executed(ctx.child("create2"), &layout("two"), blocks[0].clone())
                .await
                .unwrap();
        let mut store = extend(store, &blocks[1..]).await;
        let reader = store.published();
        // Delivered again in the acknowledgement window, older blocks never move it back.
        for b in [&blocks[1], &blocks[0], &blocks[2]] {
            let (s, verdict) = store.deliver_executed(b.clone()).await.unwrap();
            assert!(verdict.is_ok());
            store = s;
        }
        assert_eq!(reader.tip().header, header(&blocks[2]));
        drop(store);
    });
}

// ---- Q4: applied state matches its header ----

#[test]
fn applied_root_matches_header() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(8)).await;
        let mut store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        assert_eq!(
            scheme1(&store.state().root()),
            header(&blocks[0]).state_root
        );
        for b in &blocks[1..] {
            store = extend(store, std::slice::from_ref(b)).await;
            assert_eq!(scheme1(&store.state().root()), header(b).state_root);
        }
    });
}

#[test]
fn root_mismatch_halts() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(1)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let mut store = certify(store, &blocks[1]).await;
        let reader = store.published();
        store.hooks.wrong_root = true;
        assert!(matches!(
            store.deliver_executed(blocks[1].clone()).await,
            Err(Error::Corrupt(_))
        ));
        assert_eq!(reader.tip().header.height, 0);
    });
}

// ---- M2: history checks before and after the append ----

/// A block whose `history_root` disagrees with the staged MMR is refused, and nothing is staged.
#[test]
fn history_checked_before_append() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let store = certify(store, &blocks[1]).await;
        // Block 2 claiming the history of a chain without block 1.
        let mut wrong = blocks[2].clone();
        wrong.header[185..217].copy_from_slice(&header(&blocks[1]).history_root.0);
        let (store, verdict) = store.certify_executed(wrong, Vec::new()).await.unwrap();
        assert!(matches!(verdict, Err(Reject::HistoryRoot)));
        let store = certify(store, &blocks[2]).await;
        let store = deliver(store, &blocks[1]).await;
        let store = deliver(store, &blocks[2]).await;
        assert_eq!(tip_height(&store), 2);
    });
}

/// After block h commits, the MMR holds h + 1 leaves with the root block h + 1's header carries.
#[test]
fn history_count_and_root_after_append() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let mut store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        for h in 0..6 {
            assert_eq!(store.history().leaves(), h as u64 + 1);
            assert_eq!(
                store.history().root().unwrap(),
                header(&blocks[h + 1]).history_root
            );
            store = extend(store, &blocks[h + 1..h + 2]).await;
        }
    });
}

/// After block h commits, the WAL keeps only blocks h − 1 and h: what G4 needs.
#[test]
fn wal_keeps_only_what_restart_needs() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(5)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        assert_eq!(store.wal.oldest(), Some(0));
        let store = extend(store, &blocks[1..6]).await;
        assert_eq!((store.wal.oldest(), store.wal.newest()), (Some(4), Some(5)));
        drop(store);
        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        assert_eq!(tip_height(&store), 5);
    });
}

/// `holds`: the committed block and every cached one, nothing else; a delivered block's cache
/// entry becomes the committed block.
#[test]
fn holds_committed_and_cached() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(3)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        assert!(store.holds(0, &digest(&blocks[0])));
        assert!(!store.holds(1, &digest(&blocks[1])));
        let store = certify(store, &blocks[1]).await;
        assert!(store.holds(1, &digest(&blocks[1])));
        assert!(
            !store.holds(2, &digest(&blocks[1])),
            "the key is the height and digest"
        );
        assert!(!store.holds(2, &digest(&blocks[2])));
        let store = deliver(store, &blocks[1]).await;
        assert!(store.holds(1, &digest(&blocks[1])));
        assert!(
            !store.holds(0, &digest(&blocks[1])),
            "the committed block at its height only"
        );
        assert!(
            !store.holds(0, &digest(&blocks[0])),
            "genesis is below the committed block"
        );
    });
}
