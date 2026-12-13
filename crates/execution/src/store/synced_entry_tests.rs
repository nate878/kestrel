//! G4 and O-S4: a synced boundary entry (Y5) is never executed or re-applied, and a WAL entry
//! of another kind is corrupt.

use super::{
    disk::{BoundaryStore, Wal},
    handover_tests::{B, Chain, X, chain, hand_over, peer_state},
    tests::*,
    *,
};
use commonware_runtime::Supervisor as _;

/// A store committed through X − 1 under `prefix`, closed.
async fn store_below_x(ctx: &Ctx, chain: &Chain, prefix: &str) {
    let store = TestStore::create_executed(
        ctx.child("create"),
        &layout(prefix),
        chain.blocks[0].clone(),
    )
    .await
    .unwrap();
    drop(extend(store, &chain.blocks[1..X as usize]).await);
}

fn retained(block: &Block) -> Retained {
    Retained {
        header: block.header.clone(),
        receipts: block.receipts.clone(),
    }
}

async fn opens_corrupt(ctx: &Ctx, prefix: &str, what: &str) {
    let opened = TestStore::open(ctx.child("open"), &layout(prefix)).await;
    assert!(
        matches!(&opened, Err(Error::Corrupt(m)) if m.contains(what)),
        "{prefix}: {:?}",
        opened.err()
    );
}

/// A synced boundary entry at h whose state is not at r_h is corrupt: its (empty) changes are
/// never re-applied, even with the parent's state and WAL entry at hand.
#[test]
fn synced_entry_never_reapplied() {
    run(|ctx| async move {
        let chain = chain(&ctx, "reapply", false).await;
        store_below_x(&ctx, &chain, "node").await;
        let x = &chain.blocks[X as usize];
        let wal = Wal::init(ctx.child("wal"), "node", u64::MAX)
            .await
            .unwrap()
            .0;
        drop(
            wal.append_synced(X, retained(x), finalization(&digest(x)))
                .await
                .unwrap(),
        );
        let r_x = peer_state(&ctx, &chain, X, "r").await.root();
        let boundary = BoundaryStore::init(ctx.child("boundary"), "node")
            .await
            .unwrap();
        drop(
            boundary
                .put(Boundary {
                    height: X,
                    digest: digest(x),
                    state_root: r_x,
                    history_leaves: X + 1,
                    history_root: header(&chain.blocks[X as usize + 1]).history_root,
                })
                .await
                .unwrap(),
        );
        opens_corrupt(&ctx, "node", "synced boundary entry").await;
    });
}

/// A synced boundary entry above the boundary is corrupt: it is never executed.
#[test]
fn synced_entry_above_boundary_is_corrupt() {
    run(|ctx| async move {
        let chain = chain(&ctx, "above", false).await;
        store_below_x(&ctx, &chain, "node").await;
        let wal = Wal::init(ctx.child("wal"), "node", u64::MAX)
            .await
            .unwrap()
            .0;
        let x = &chain.blocks[X as usize];
        drop(
            wal.append_synced(X, retained(x), finalization(&digest(x)))
                .await
                .unwrap(),
        );
        opens_corrupt(&ctx, "node", "synced boundary entry").await;
    });
}

/// A WAL entry of an unknown kind, a synced entry with changes or without a finalization of
/// its own block, or a finalized block's entry with a finalization, is a malformed frame.
#[test]
fn wal_entry_kinds_decode_strictly() {
    run(|ctx| async move {
        let chain = chain(&ctx, "kinds", false).await;
        let x = &chain.blocks[X as usize];
        let synced = Block {
            changes: Default::default(),
            ..x.clone()
        };
        let (own, other) = (
            finalization(&digest(x)),
            finalization(&digest(&chain.blocks[1])),
        );
        for (prefix, kind, block, fin) in [
            ("unknown", 2, x.clone(), Vec::new()),
            ("changes", 1, x.clone(), own.clone()),
            ("unfinalized", 1, synced.clone(), Vec::new()),
            ("other", 1, synced.clone(), other),
            ("finalized", 0, x.clone(), own.clone()),
            ("executed", 0, x.clone(), Vec::new()),
        ] {
            store_below_x(&ctx, &chain, prefix).await;
            let wal = Wal::init(ctx.child("wal"), prefix, u64::MAX)
                .await
                .unwrap()
                .0;
            drop(wal.append_raw(X, kind, block, fin).await.unwrap());
            if prefix == "executed" {
                // The control: a finalized block above the boundary, removed for redelivery.
                let store = TestStore::open(ctx.child("open"), &layout(prefix))
                    .await
                    .unwrap();
                assert_eq!(tip_height(&store), X - 1);
                assert_eq!(store.wal.newest(), Some(X - 1));
            } else {
                opens_corrupt(&ctx, prefix, "kind").await;
            }
        }
        // A finalization one byte over its bound fails the codec's length check at replay.
        store_below_x(&ctx, &chain, "oversized").await;
        let wal = Wal::init(ctx.child("wal"), "oversized", u64::MAX)
            .await
            .unwrap()
            .0;
        let oversized = vec![0; crate::store::FINALIZATION_MAX + 1];
        drop(wal.append_raw(X, 1, synced, oversized).await.unwrap());
        opens_corrupt(&ctx, "oversized", "").await;
    });
}

/// A synced entry with a finalization of 127 signers, the largest, is written and read back.
#[test]
fn synced_entry_at_the_finalization_bound() {
    run(|ctx| async move {
        let chain = chain(&ctx, "bound", false).await;
        let x = &chain.blocks[X as usize];
        let largest = finalization_by(&digest(x), 127);
        assert_eq!(largest.len() + 4, FINALIZATION_MAX);
        let wal = Wal::init(ctx.child("wal"), "node", u64::MAX)
            .await
            .unwrap()
            .0;
        drop(
            wal.append_synced(X, retained(x), largest.clone())
                .await
                .unwrap(),
        );
        let (_, replay) = Wal::init(ctx.child("reopen"), "node", X).await.unwrap();
        assert_eq!(replay.tip.map(|at| at.finalization), Some(largest));
    });
}

/// AP6 takes a synced entry at the boundary's parent only if it is that parent: a synced entry
/// of another block at X, below X + 1's committed entry, is corrupt.
#[test]
fn synced_parent_of_another_block_is_corrupt() {
    run(|ctx| async move {
        let chain = chain(&ctx, "parent", false).await;
        let (store, _) = hand_over(&ctx, &chain, X, B, None, "a").await.unwrap();
        drop(extend(store, &chain.blocks[X as usize + 1..=X as usize + 1]).await);
        // A sibling of X: the same height, another timestamp.
        let x = &chain.blocks[X as usize];
        let mut sibling = retained(x);
        sibling.header[49] ^= 1;
        let sibling_digest = kestrel_protocol::header::block_digest(&sibling.header);
        Wal::remove(&ctx, "node").await.unwrap();
        let wal = Wal::init(ctx.child("wal"), "node", u64::MAX)
            .await
            .unwrap()
            .0;
        let wal = wal
            .append_synced(X, sibling, finalization(&sibling_digest))
            .await
            .unwrap();
        drop(
            wal.append(X + 1, chain.blocks[X as usize + 1].clone())
                .await
                .unwrap(),
        );
        opens_corrupt(&ctx, "node", "synced").await;
    });
}

/// The handover writes its synced entry into an empty WAL (Y5 step 4), so a synced entry is
/// the WAL's oldest: one at X above another at X − 1 is corrupt.
#[test]
fn synced_entry_after_another_entry_is_corrupt() {
    run(|ctx| async move {
        let chain = chain(&ctx, "two", false).await;
        let (store, _) = hand_over(&ctx, &chain, X, B, None, "two").await.unwrap();
        drop(store);
        let (below, x) = (&chain.blocks[X as usize - 1], &chain.blocks[X as usize]);
        Wal::remove(&ctx, "node").await.unwrap();
        let wal = Wal::init(ctx.child("wal"), "node", u64::MAX)
            .await
            .unwrap()
            .0;
        let wal = wal
            .append_synced(X - 1, retained(below), finalization(&digest(below)))
            .await
            .unwrap();
        drop(
            wal.append_synced(X, retained(x), finalization(&digest(x)))
                .await
                .unwrap(),
        );
        opens_corrupt(&ctx, "node", "oldest").await;
    });
}

/// AP6 across a crash in X + 2's commit: stopped after its WAL entry, the boundary is still
/// X + 1 and X's finalization is given; stopped after its boundary record, recovery finishes the
/// commit, prunes X's entry and gives none.
#[test]
fn synced_finalization_across_a_crash_at_x_plus_2() {
    run(|ctx| async move {
        let chain = chain(&ctx, "crash", false).await;
        let (store, _) = hand_over(&ctx, &chain, X, B, None, "crash").await.unwrap();
        let x_final = finalization(&digest(&chain.blocks[X as usize]));
        let mut store = extend(store, &chain.blocks[X as usize + 1..=X as usize + 1]).await;
        let next = &chain.blocks[X as usize + 2];
        for (label, point, after) in [
            ("wal", Point::AfterWal, Some(x_final.as_slice())),
            ("boundary", Point::AfterBoundary, None),
        ] {
            store.hooks.stop = Some(point);
            assert!(matches!(
                store.deliver_executed(next.clone()).await,
                Err(Error::Stopped(p)) if p == point
            ));
            store = TestStore::open(ctx.child(label), &layout("node"))
                .await
                .unwrap();
            assert_eq!(store.synced_finalization(), after, "{label}");
        }
    });
}
