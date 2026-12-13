//! G4: a crash before and after every store step restarts cleanly, and stores off the boundary
//! halt the node. A crash is the end of a deterministic run: its unsynced writes are lost.

use super::{archive_tests::assert_archive, disk::BoundaryStore, tests::*, *};
use crate::state::scheme1;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};

const POINTS: [Point; 8] = [
    Point::BeforeWal,
    Point::AfterWal,
    Point::BeforeBoundary,
    Point::AfterBoundary,
    Point::AfterHistory,
    Point::AfterState,
    Point::AfterArchive,
    Point::AfterPublish,
];

/// Creates storage, commits blocks 1 and 2, then certifies and finalizes block 3, stopping at
/// `point`. Returns the storage a crash there leaves.
fn crash_at(point: Point) -> deterministic::Checkpoint {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(5)).await;
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let mut store = extend(store, &blocks[1..3]).await;
        store.hooks.stop = Some(point);
        let stopped = match store.certify(blocks[3].clone()).await {
            Err(e) => e,
            Ok((store, verdict)) => {
                assert!(verdict.is_ok());
                match store.finalize(digest(&blocks[3])).await {
                    Err(e) => e,
                    Ok(_) => unreachable!("{point:?} was not reached"),
                }
            }
        };
        assert!(matches!(stopped, Error::Stopped(p) if p == point));
    });
    checkpoint
}

/// Asserts both stores and the tip are at block `h` of `blocks`.
fn assert_at(store: &TestStore, blocks: &[Block], h: usize) {
    assert_eq!(tip_height(store), h as u64);
    assert_eq!(store.published().tip().header, header(&blocks[h]));
    assert_eq!(
        scheme1(&store.state().root()),
        header(&blocks[h]).state_root
    );
    assert_eq!(store.history().leaves(), h as u64 + 1);
    assert_eq!(
        store.history().root().unwrap(),
        header(&blocks[h + 1]).history_root
    );
}

#[test]
fn crash_between_wal_qmdb_mmr_publish() {
    for point in POINTS {
        let checkpoint = crash_at(point);
        deterministic::Runner::from(checkpoint).start(|ctx| async move {
            let blocks = build(&ctx, "ref2", &linear(6)).await;
            let d3 = digest(&blocks[3]);
            // Consensus finalized block 3 in every case.
            let finalized = BTreeMap::from([(3, d3)]);
            let (store, unresolved) =
                TestStore::open(ctx.child("open"), &layout("node"), &finalized)
                    .await
                    .unwrap();
            let store = if point == Point::BeforeWal {
                // Never certified here: the WAL does not hold it, so the caller must deliver it.
                assert_eq!(unresolved, finalized);
                assert_at(&store, &blocks, 2);
                deliver(store, &blocks[3]).await
            } else {
                assert!(unresolved.is_empty(), "{point:?}");
                store
            };
            assert_at(&store, &blocks, 3);
            assert_archive(&store, &blocks, 3).await;
            let store = extend(store, &blocks[4..6]).await;
            assert_at(&store, &blocks, 5);
            assert_archive(&store, &blocks, 5).await;
        });
    }
}

/// A crash after the MMR sync and before the QMDB commit: the boundary record is the commit
/// point, so restart re-applies block 3's state from the WAL even with no finalization
/// re-delivered.
#[test]
fn crash_between_store_syncs_restarts() {
    let checkpoint = crash_at(Point::AfterHistory);
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let blocks = build(&ctx, "ref2", &linear(6)).await;
        let (store, _) = TestStore::open(ctx.child("open"), &layout("node"), &BTreeMap::new())
            .await
            .unwrap();
        assert_at(&store, &blocks, 3);
        drop(store);
        // And again: a restart of a recovered store is a no-op.
        let (store, _) = TestStore::open(ctx.child("open2"), &layout("node"), &BTreeMap::new())
            .await
            .unwrap();
        assert_at(&store, &blocks, 3);
    });
}

/// A boundary record that neither store can reach is corruption: the node halts.
#[test]
fn restart_halts_on_stores_off_the_boundary() {
    type Tamper = fn(&mut Boundary);
    let cases: [(Tamper, &str); 3] = [
        (|b| b.state_root = Digest::from([7; 32]), "state root"),
        (|b| b.history_root = Digest::from([7; 32]), "history root"),
        (|b| b.height += 5, "height beyond the MMR"),
    ];
    for (tamper, what) in cases {
        deterministic::Runner::default().start(|ctx| async move {
            let blocks = build(&ctx, "ref", &linear(3)).await;
            let store =
                TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                    .await
                    .unwrap();
            drop(extend(store, &blocks[1..3]).await);
            let boundary = BoundaryStore::init(ctx.child("tamper"), "node")
                .await
                .unwrap();
            let mut record = boundary.get().unwrap();
            tamper(&mut record);
            drop(boundary.put(record).await.unwrap());
            let opened =
                TestStore::open(ctx.child("open"), &layout("node"), &BTreeMap::new()).await;
            assert!(matches!(opened, Err(Error::Corrupt(_))), "{what}");
        });
    }
}

/// `create` refuses a data directory that already holds storage.
#[test]
fn create_refuses_existing_storage() {
    deterministic::Runner::default().start(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(1)).await;
        let store = TestStore::create_executed(ctx.child("a"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        drop(store);
        assert!(
            TestStore::create_executed(ctx.child("b"), &layout("node"), blocks[0].clone())
                .await
                .is_err()
        );
        // A genesis block with a wrong root is refused, and leaves nothing that opens.
        let mut bad = blocks[0].clone();
        bad.header[153] ^= 1;
        assert!(matches!(
            TestStore::create_executed(ctx.child("c"), &layout("bad"), bad).await,
            Err(Error::BadGenesis(Reject::StateRoot))
        ));
        assert!(
            TestStore::open(ctx.child("d"), &layout("bad"), &BTreeMap::new())
                .await
                .is_err()
        );
    });
}
