//! R3 and G4 step 3: the retained-block archive holds every committed block, is pruned at the
//! retention boundary, and is checked and repaired on restart.

use super::{archive::BlockArchive, tests::*, *};
use crate::state::{self, PINNED};
use commonware_runtime::{Runner as _, Storage as _, Supervisor as _, deterministic};
use commonware_storage::metadata::{Config as MetadataConfig, Metadata};
use commonware_utils::sequence::{FixedBytes, U64};

/// The storage configuration ID of the layout before the retained-block archive (S4 PR 3a).
const PRE_ARCHIVE_ID: &str = "a20312d77261cef7fbaf30b890227d6c7e595273406c1c0cb6e51a08414954c4";
/// The configuration ID of the layout before R3 kept V2's window (format version 2): such a
/// directory may have pruned headers a V2 walk reads.
const PRE_FLOOR_ID: &str = "3e6a4ec332ba51fbde79343732d91febe2c38a7a7c1ccc59245ae4ad1b9c0bb9";

fn retained(b: &Block) -> Retained {
    Retained {
        header: b.header.clone(),
        receipts: b.receipts.clone(),
    }
}

async fn assert_holds(store: &TestStore, blocks: &[Block], heights: std::ops::RangeInclusive<u64>) {
    for h in heights {
        assert_eq!(
            store.retained(h).await.unwrap(),
            Some(retained(&blocks[h as usize])),
            "block {h}"
        );
    }
}

/// The archive holds exactly blocks from its floor through `tip`, and nothing above.
pub(super) async fn assert_archive(store: &TestStore, blocks: &[Block], tip: u64) {
    let from = store.retained_from().unwrap_or(0);
    assert_holds(store, blocks, from..=tip).await;
    assert_eq!(store.archive.last(), Some(tip));
    assert_eq!(store.retained(tip + 1).await.unwrap(), None);
}

async fn open_node(ctx: &Ctx, label: &'static str) -> Result<TestStore, Error> {
    TestStore::open(ctx.child(label), &layout("node")).await
}

/// Commits blocks 1 and 2, then certifies and delivers block 3, stopping after its QMDB commit
/// and before its archive write. Returns the storage that crash leaves.
fn crash_before_archive() -> deterministic::Checkpoint {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(4)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let store = extend(store, &blocks[1..3]).await;
        let mut store = certify(store, &blocks[3]).await;
        store.hooks.stop = Some(Point::AfterState);
        let stopped = store.deliver_executed(blocks[3].clone()).await;
        assert!(matches!(stopped, Err(Error::Stopped(Point::AfterState))));
    });
    checkpoint
}

#[test]
fn archive_holds_every_committed_block() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let store = extend(store, &blocks[1..6]).await;
        // Certified, not finalized: not committed, so not archived.
        let store = certify(store, &blocks[6]).await;
        assert_holds(&store, &blocks, 0..=5).await;
        assert_eq!(store.retained(6).await.unwrap(), None);
        // A lookup outside the retained range is nothing, not an error.
        assert_eq!(store.retained(1_000).await.unwrap(), None);
        drop(store);
        let store = open_node(&ctx, "open").await.unwrap();
        assert_holds(&store, &blocks, 0..=5).await;
    });
}

#[test]
fn archive_pruned_at_retention_boundary() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(14)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let store = extend(store, &blocks[1..13]).await;
        // Pruning periods of eight heights in tests: b = 6 is inside the first, so nothing is
        // pruned yet.
        let store = store.prune_retained(6, Kept::for_tests(4)).await.unwrap().0;
        assert_eq!(store.retained_from(), Some(0));
        assert_holds(&store, &blocks, 0..=12).await;
        // A boundary past the tip prunes only below the period where G5's acknowledgement
        // window starts: it is reported as the window's start, 8, not capped.
        let (store, kept) = store.prune_retained(100, Kept::for_tests(4)).await.unwrap();
        assert_eq!(
            kept,
            Retention {
                b: 8,
                capped: false
            }
        );
        assert_eq!(store.retained_from(), Some(8));
        assert_holds(&store, &blocks, 8..=12).await;
        // A lower boundary later never lowers the durable floor: the reopen below would
        // otherwise find a hole between it and the tip.
        let store = store.prune_retained(2, Kept::for_tests(4)).await.unwrap().0;
        assert_eq!(store.archive.floor(), Some(8));
        let store = extend(store, &blocks[13..15]).await;
        assert_holds(&store, &blocks, 8..=14).await;
        drop(store);
        let store = open_node(&ctx, "open").await.unwrap();
        assert_eq!(store.retained_from(), Some(8));
        assert_holds(&store, &blocks, 8..=14).await;
    });
}

/// A stop between the QMDB commit and the archive write: restart rewrites block 3's entry from
/// the WAL.
#[test]
fn restart_rewrites_missing_archive_entry() {
    deterministic::Runner::from(crash_before_archive()).start(|ctx| async move {
        let blocks = build(&ctx, "ref2", &linear(4)).await;
        let store = open_node(&ctx, "open").await.unwrap();
        assert_eq!(tip_height(&store), 3);
        assert_holds(&store, &blocks, 0..=3).await;
        let store = extend(store, &blocks[4..5]).await;
        assert_holds(&store, &blocks, 0..=4).await;
    });
}

/// An archive entry above the boundary: no G2 step writes one, so the node halts.
#[test]
fn restart_halts_on_archive_ahead_of_boundary() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(4)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        drop(extend(store, &blocks[1..4]).await);
        let archive = BlockArchive::init(ctx.child("tamper"), "node")
            .await
            .unwrap();
        drop(
            archive
                .put(4, digest(&blocks[4]), retained(&blocks[4]))
                .await
                .unwrap(),
        );
        assert!(matches!(
            open_node(&ctx, "open").await,
            Err(Error::Corrupt(_))
        ));
    });
}

/// A floor at h − 1 reopens, but a floor raised to the boundary h is corruption: R3 always
/// keeps the tip's parent (G4 step 3).
#[test]
fn restart_halts_on_floor_at_h() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(5)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        drop(extend(store, &blocks[1..6]).await);
        for (floor, opens) in [(4, true), (5, false)] {
            let archive = BlockArchive::init(ctx.child("tamper"), "node")
                .await
                .unwrap();
            drop(archive.set_floor(floor).await.unwrap());
            let r = open_node(&ctx, "open").await.err();
            if opens {
                assert!(r.is_none(), "floor {floor}: {r:?}");
            } else {
                assert!(
                    matches!(&r, Some(Error::Corrupt(why)) if why.contains("floor")),
                    "floor {floor}: {r:?}"
                );
            }
        }
    });
}

/// An archive entry at the boundary other than the committed block, under either digest, or
/// the committed block's own bytes under another digest, is corruption.
#[test]
fn restart_halts_on_wrong_archive_entry() {
    // (block whose digest is the key, block whose bytes are the value)
    for (key, value) in [(4, 4), (3, 4), (4, 3)] {
        deterministic::Runner::from(crash_before_archive()).start(move |ctx| async move {
            let blocks = build(&ctx, "ref2", &linear(4)).await;
            let archive = BlockArchive::init(ctx.child("tamper"), "node")
                .await
                .unwrap();
            drop(
                archive
                    .put(3, digest(&blocks[key]), retained(&blocks[value]))
                    .await
                    .unwrap(),
            );
            assert!(
                matches!(open_node(&ctx, "open").await, Err(Error::Corrupt(_))),
                "key {key}, value {value}"
            );
        });
    }
}

/// A hole below the boundary is corruption, even though the boundary's own entry is intact.
/// Commonware reports a lost section that has a validation marker, so the markers go too: what
/// is left is what a truncation in an unmarked section leaves, which only the floor-to-h check
/// sees.
#[test]
fn restart_halts_on_archive_hole() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(9)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        drop(extend(store, &blocks[1..10]).await);
        // Heights 4–7 are the second section of four.
        for partition in ["node-archive-keys", "node-archive-values"] {
            ctx.remove(partition, Some(&4u64.to_be_bytes()))
                .await
                .unwrap();
        }
        ctx.remove("node-archive-sections", None).await.unwrap();
        let r = open_node(&ctx, "open").await;
        assert!(
            matches!(&r, Err(Error::Corrupt(why)) if why.contains("hole")),
            "{:?}",
            r.err()
        );
    });
}

/// Y6.2, G4 step 3: the state sizes record must reach down to its origin or the archive's floor.
/// CW starts a fixed journal at its oldest surviving blob, so a lost oldest blob looks like a
/// prune: G4 refuses it. A real prune, which moves the floor first, reopens.
#[test]
fn restart_halts_on_sizes_record_missing_its_oldest_blob() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(13)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let store = extend(store, &blocks[1..10]).await;
        assert_eq!(store.archive.sizes_held(), 0..10);
        drop(store);
        // Heights 0–3 are the first blob of four; its checkpoint goes too.
        ctx.remove("node-state-sizes-blobs", Some(&0u64.to_be_bytes()))
            .await
            .unwrap();
        ctx.remove("node-state-sizes-metadata", None).await.unwrap();
        let r = open_node(&ctx, "open").await;
        assert!(
            matches!(&r, Err(Error::Corrupt(why)) if why.contains("state sizes")),
            "{:?}",
            r.err()
        );
    });
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(13)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let store = extend(store, &blocks[1..14]).await;
        let (store, _) = store.prune_retained(13, Kept::for_tests(4)).await.unwrap();
        let floor = store.archive.floor().unwrap();
        assert!(
            store.archive.sizes_held().start > 0,
            "the prune removed a blob"
        );
        assert!(store.archive.sizes_held().start <= floor);
        drop(store);
        let store = open_node(&ctx, "reopen").await.unwrap();
        assert_eq!(store.archive.sizes_held().end, 14);
    });
}

/// R3, Y6.4: below the archive's durable floor a backfill reply holds nothing, even a block an
/// interrupted prune left behind (the floor is synced before CW removes sections).
#[test]
fn backfill_stops_at_the_durable_floor() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(9)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let mut store = extend(store, &blocks[1..10]).await;
        store.archive = store.archive.set_floor(8).await.unwrap();
        assert!(
            store.retained(3).await.unwrap().is_some(),
            "the prune was cut short"
        );
        assert!(store.backfill_block(3).await.unwrap().is_none());
        assert!(store.backfill_block(8).await.unwrap().is_some());
    });
}

/// A data directory created before the archive, or before R3 kept V2's window, has an old
/// configuration ID: it refuses to open, before any database opens, and is recreated rather
/// than backfilled.
#[test]
fn pre_archive_directory_refused() {
    for id in [PRE_ARCHIVE_ID, PRE_FLOOR_ID] {
        refused_with(id);
    }
}

fn refused_with(id: &str) {
    let old: [u8; 32] =
        std::array::from_fn(|i| u8::from_str_radix(&id[2 * i..2 * i + 2], 16).unwrap());
    assert_ne!(PINNED.id(), old);
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        drop(extend(store, &blocks[1..3]).await);
        let cfg = MetadataConfig {
            partition: "node-state-config".into(),
            codec_config: (),
        };
        let ids = Metadata::<_, U64, FixedBytes<32>>::init(ctx.child("old_id"), cfg)
            .await
            .unwrap();
        drop(
            ids.put_sync(U64::new(0), FixedBytes::new(old))
                .await
                .unwrap(),
        );
        assert!(matches!(
            open_node(&ctx, "open").await,
            Err(Error::State(state::Error::ConfigIdMismatch { .. }))
        ));
    });
}

/// b past the tip keeps G5's acknowledgement window, the tip and the 4 heights below it, which
/// includes the tip's parent. When the window starts a section, only that section is kept, and
/// the store reopens and extends.
#[test]
fn archive_pruned_to_the_tips_parent() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(14)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        // At tip 11, the window starts at 7, in the first period: nothing is pruned.
        let store = extend(store, &blocks[1..12]).await;
        let store = store
            .prune_retained(100, Kept::for_tests(4))
            .await
            .unwrap()
            .0;
        assert_eq!(store.retained_from(), Some(0));
        // At tip 12, the window starts at 8, a period and section start: the archive keeps
        // 8 … 12.
        let store = extend(store, &blocks[12..13]).await;
        let store = store
            .prune_retained(100, Kept::for_tests(4))
            .await
            .unwrap()
            .0;
        assert_eq!(store.retained_from(), Some(8));
        assert_eq!(store.retained(7).await.unwrap(), None);
        assert_archive(&store, &blocks, 12).await;
        drop(store);
        let store = open_node(&ctx, "open").await.unwrap();
        assert_archive(&store, &blocks, 12).await;
        let store = extend(store, &blocks[13..15]).await;
        assert_archive(&store, &blocks, 14).await;
    });
}
