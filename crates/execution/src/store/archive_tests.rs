//! R3 and G4 step 3: the retained-block archive holds every committed block, is pruned at the
//! retention boundary, and is checked and repaired on restart.

use super::{archive::BlockArchive, tests::*, *};
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};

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

async fn open_node(ctx: &Ctx, label: &'static str) -> Result<TestStore, Error> {
    TestStore::open(ctx.child(label), &layout("node"), &BTreeMap::new())
        .await
        .map(|(store, _)| store)
}

/// Commits blocks 1 and 2, then certifies and finalizes block 3, stopping after its QMDB commit
/// and before its archive write. Returns the storage that crash leaves.
fn crash_before_archive() -> deterministic::Checkpoint {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(4)).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        let store = extend(store, &blocks[1..3]).await;
        let mut store = certify(store, &blocks[3]).await;
        store.hooks.stop = Some(Point::AfterState);
        let stopped = store.finalize(digest(&blocks[3])).await;
        assert!(matches!(stopped, Err(Error::Stopped(Point::AfterState))));
    });
    checkpoint
}

#[test]
fn archive_holds_every_committed_block() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        let store = extend(store, &blocks[1..6]).await;
        // Certified, not finalized: not committed, so not archived.
        let store = certify(store, &blocks[6]).await;
        assert_holds(&store, &blocks, 0..=5).await;
        assert_eq!(store.retained(6).await.unwrap(), None);
        drop(store);
        let store = open_node(&ctx, "open").await.unwrap();
        assert_holds(&store, &blocks, 0..=5).await;
    });
}

#[test]
fn archive_pruned_at_retention_boundary() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(12)).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        let store = extend(store, &blocks[1..11]).await;
        // Sections of four heights in tests: b = 6 keeps section 4–7 and up.
        let store = store.prune_retained(6).await.unwrap();
        assert_eq!(store.retained_from(), Some(4));
        assert_eq!(store.retained(3).await.unwrap(), None);
        assert_holds(&store, &blocks, 4..=10).await;
        // A boundary past the tip prunes only below the tip's section: the tip stays.
        let store = store.prune_retained(100).await.unwrap();
        assert_eq!(store.retained_from(), Some(8));
        assert_holds(&store, &blocks, 8..=10).await;
        let store = extend(store, &blocks[11..13]).await;
        assert_holds(&store, &blocks, 8..=12).await;
        drop(store);
        let store = open_node(&ctx, "open").await.unwrap();
        assert_eq!(store.retained_from(), Some(8));
        assert_holds(&store, &blocks, 8..=12).await;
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
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        drop(extend(store, &blocks[1..4]).await);
        let archive = BlockArchive::init(ctx.child("tamper"), "node")
            .await
            .unwrap();
        drop(
            archive
                .put(4, digest(&blocks[4]), &retained(&blocks[4]))
                .await
                .unwrap(),
        );
        assert!(matches!(
            open_node(&ctx, "open").await,
            Err(Error::Corrupt(_))
        ));
    });
}

/// An archive entry at the boundary other than the committed block (under either digest) is
/// corruption.
#[test]
fn restart_halts_on_wrong_archive_entry() {
    for under_own_digest in [false, true] {
        deterministic::Runner::from(crash_before_archive()).start(|ctx| async move {
            let blocks = build(&ctx, "ref2", &linear(4)).await;
            let key = if under_own_digest {
                digest(&blocks[3])
            } else {
                digest(&blocks[4])
            };
            let archive = BlockArchive::init(ctx.child("tamper"), "node")
                .await
                .unwrap();
            drop(archive.put(3, key, &retained(&blocks[4])).await.unwrap());
            assert!(
                matches!(open_node(&ctx, "open").await, Err(Error::Corrupt(_))),
                "{under_own_digest}"
            );
        });
    }
}
