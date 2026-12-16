//! D-6 as storage tests (decision 0053, D-11): the pruned-floor cases under the store's
//! test-only retention (archive sections of 4 heights, a pruning period of 8, `Kept` of 4)
//! rather than in the sim.

use super::handover_tests::{Chain, X, chain};
use super::{tests::*, *};
use crate::state::Peer;
use commonware_runtime::Supervisor as _;
use std::sync::Arc;

const KEPT: Kept = Kept::for_tests(4);

/// The handover to `x` with floor `b`, every request answered by `peer`'s store; the store
/// opened at `x`.
async fn hand_over_from(ctx: &Ctx, peer: Arc<TestStore>, b: u64, label: &str) -> TestStore {
    let (x, offer) = peer.sync_offer().await.unwrap();
    let mut handover = Handover::begin(ctx.child("handover"), &layout(label), x, b, KEPT)
        .await
        .unwrap();
    let source = Peer {
        offer,
        source: peer.clone(),
    };
    handover.sync_state(source).await.unwrap();
    while let Some(next) = handover.next() {
        let mut blocks = Vec::new();
        for height in (next.saturating_sub(BACKFILL_BATCH as u64 - 1).max(b)..=next).rev() {
            blocks.push(peer.backfill_block(height).await.unwrap().unwrap());
        }
        let Backfilled::Accepted(accepted) = handover.backfill(blocks).await.unwrap() else {
            unreachable!("an honest response was refused");
        };
        handover = accepted;
    }
    let pins = peer.history().pins(b).await.unwrap();
    let Finished::Open(store) = handover
        .finish(pins, finalization(&x.digest))
        .await
        .unwrap()
    else {
        unreachable!("an honest peer's pins were refused");
    };
    store
}

/// The peer of `chain` committed only through `tip`.
async fn peer_at(ctx: &Ctx, chain: &Chain, tip: u64, label: &str) -> TestStore {
    let peer = TestStore::create_executed(
        ctx.child("peer_at"),
        &layout(label),
        chain.blocks[0].clone(),
    )
    .await
    .unwrap();
    extend(peer, &chain.blocks[1..=tip as usize]).await
}

/// D-6, the exact pruned floor: the peer prunes by R3 at its tip, and X = that tip's b, from R3's
/// own rule, is the peer's archive floor; the offer's s is its pruned sync boundary. The peer
/// serves every block down to b and nothing below it, and the handover opens at X.
#[test]
fn handover_at_the_pruned_floor() {
    run(|ctx| async move {
        let chain = chain(&ctx, "floor", true).await;
        let tip = X;
        let peer = peer_at(&ctx, &chain, tip, "floor-short").await;
        let (peer, _) = peer.prune_retained(tip, KEPT).await.unwrap();
        let floor = peer.archive.floor().unwrap();
        let b = retention(u64::MAX, tip, KEPT).b;
        assert!(b > 0, "the prune moved the archive's floor");
        assert_eq!(b, floor, "R3's b at X is the peer's archive floor");
        let (x, offer) = peer.sync_offer().await.unwrap();
        assert_eq!(x.height, tip);
        assert!(
            offer.range.start > 0,
            "the prune moved the state's sync boundary"
        );
        assert!(peer.backfill_block(b).await.unwrap().is_some());
        assert!(peer.backfill_block(b - 1).await.unwrap().is_none());
        let store = hand_over_from(&ctx, Arc::new(peer), b, "node").await;
        assert_eq!(store.archive.floor(), Some(b));
        assert_eq!(store.archive.sizes_held().end, tip + 1);
    });
}

/// D-6, decision 0034's residual 1: a handover to an older X begins and syncs its state; the
/// peer then prunes past that X, so the blocks it still needs are not held: no reply, never an
/// error, and the handover waits (D-10 bounds it). A handover to the newer X then succeeds.
#[test]
fn sync_to_a_pruned_x_waits_and_a_newer_x_succeeds() {
    run(|ctx| async move {
        let chain = chain(&ctx, "past", true).await;
        let old = 6;
        let peer = peer_at(&ctx, &chain, old, "past-short").await;
        let (x_old, offer) = peer.sync_offer().await.unwrap();
        let b_old = retention(u64::MAX, old, KEPT).b;
        let mut handover = Handover::begin(ctx.child("old"), &layout("node"), x_old, b_old, KEPT)
            .await
            .unwrap();
        let peer = Arc::new(peer);
        let source = Peer {
            offer,
            source: peer.clone(),
        };
        handover.sync_state(source).await.unwrap();
        let wanted = handover.next().expect("blocks to backfill");
        drop(handover);
        let peer = Arc::into_inner(peer).expect("the only handle");
        let peer = extend(peer, &chain.blocks[old as usize + 1..=X as usize + 3]).await;
        let tip = X + 3;
        let (peer, _) = peer.prune_retained(tip, KEPT).await.unwrap();
        let floor = peer.archive.floor().unwrap();
        assert!(floor > old, "the prune passed the older X");
        assert!(peer.backfill_block(wanted).await.unwrap().is_none());
        let store = hand_over_from(&ctx, Arc::new(peer), floor, "node").await;
        assert_eq!(store.archive.sizes_held().end, tip + 1);
    });
}
