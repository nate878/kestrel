//! G4: a crash before and after every store step restarts cleanly, and stores off the boundary
//! halt the node. A crash is the end of a deterministic run: its unsynced writes are lost.

use super::{archive_tests::assert_archive, disk::BoundaryStore, tests::*, *};
use crate::state::scheme1;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};

const POINTS: [Point; 8] = [
    Point::BeforeWal,
    Point::AfterWal,
    Point::AfterBoundary,
    Point::AfterHistory,
    Point::AfterState,
    Point::AfterArchive,
    Point::AfterSize,
    Point::AfterPublish,
];

/// Creates storage, commits blocks 1 and 2, then certifies and delivers block 3, stopping at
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
        let stopped = match store.certify_executed(blocks[3].clone(), Vec::new()).await {
            Err(e) => e,
            Ok((store, verdict)) => {
                assert!(verdict.is_ok());
                match store.deliver_executed(blocks[3].clone()).await {
                    Err(e) => e,
                    Ok(_) => unreachable!("{point:?} was not reached"),
                }
            }
        };
        assert!(matches!(stopped, Error::Stopped(p) if p == point));
    });
    checkpoint
}

/// Asserts both stores, the tip and V2's index of committed headers are at block `h` of
/// `blocks`.
fn assert_at(store: &TestStore, blocks: &[Block], h: usize) {
    assert_eq!(tip_height(store), h as u64);
    assert_eq!(store.recent.range(), Some((0, h as u64)));
    assert_eq!(
        store.recent.get(h as u64).unwrap().digest,
        digest(&blocks[h])
    );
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
    // Y6.2: every committed height's state size, the tip's last.
    assert_eq!(store.archive.sizes_held(), 0..h as u64 + 1);
}

#[test]
fn crash_between_wal_qmdb_mmr_publish() {
    for point in POINTS {
        let checkpoint = crash_at(point);
        deterministic::Runner::from(checkpoint).start(|ctx| async move {
            let blocks = build(&ctx, "ref2", &linear(6)).await;
            let store = TestStore::open(ctx.child("open"), &layout("node"))
                .await
                .unwrap();
            // Before its boundary record, block 3 is not committed and marshal delivers it again
            // (G5); from the record on, restart completes its commit (G4).
            let store = if matches!(point, Point::BeforeWal | Point::AfterWal) {
                assert_at(&store, &blocks, 2);
                assert_eq!(store.wal.newest(), Some(2), "{point:?}");
                deliver(store, &blocks[3]).await
            } else {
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
/// point, so restart re-applies block 3's state from the WAL, with nothing delivered again.
#[test]
fn crash_between_store_syncs_restarts() {
    let checkpoint = crash_at(Point::AfterHistory);
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let blocks = build(&ctx, "ref2", &linear(6)).await;
        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        assert_at(&store, &blocks, 3);
        drop(store);
        // And again: a restart of a recovered store is a no-op.
        let store = TestStore::open(ctx.child("open2"), &layout("node"))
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
            let opened = TestStore::open(ctx.child("open"), &layout("node")).await;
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
            TestStore::open(ctx.child("d"), &layout("bad"))
                .await
                .is_err()
        );
    });
}
