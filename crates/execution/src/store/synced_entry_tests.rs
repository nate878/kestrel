//! G4 and O-S4: a synced boundary entry (Y5) is never executed or re-applied, and a WAL entry
//! of another kind is corrupt.

use super::{
    disk::{BoundaryStore, Wal},
    handover_tests::{Chain, X, chain, peer_state},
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
    let opened = TestStore::open(ctx.child("open"), &layout(prefix), &BTreeMap::new()).await;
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
        let wal = Wal::init(ctx.child("wal"), "node", u64::MAX, u64::MAX)
            .await
            .unwrap()
            .0;
        drop(wal.append_synced(X, retained(x)).await.unwrap());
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
        let wal = Wal::init(ctx.child("wal"), "node", u64::MAX, u64::MAX)
            .await
            .unwrap()
            .0;
        drop(
            wal.append_synced(X, retained(&chain.blocks[X as usize]))
                .await
                .unwrap(),
        );
        opens_corrupt(&ctx, "node", "synced boundary entry").await;
    });
}

/// A WAL entry of an unknown kind, or a synced entry with changes, is a malformed frame.
#[test]
fn wal_entry_kinds_decode_strictly() {
    run(|ctx| async move {
        let chain = chain(&ctx, "kinds", false).await;
        let x = &chain.blocks[X as usize];
        for (prefix, kind, block) in [
            ("unknown", 2, x.clone()),
            ("changes", 1, x.clone()),
            ("executed", 0, x.clone()),
        ] {
            store_below_x(&ctx, &chain, prefix).await;
            let wal = Wal::init(ctx.child("wal"), prefix, u64::MAX, u64::MAX)
                .await
                .unwrap()
                .0;
            drop(wal.append_raw(X, kind, block).await.unwrap());
            if kind == 0 {
                // The control: an executed block above the boundary replays.
                let (store, _) =
                    TestStore::open(ctx.child("open"), &layout(prefix), &BTreeMap::new())
                        .await
                        .unwrap();
                assert_eq!(store.pending_blocks(), vec![(X, digest(x))]);
            } else {
                opens_corrupt(&ctx, prefix, "kind").await;
            }
        }
    });
}
