//! D-6 as storage tests (decision 0053, D-11): the pruned-floor cases under the store's
//! test-only retention (archive sections of 4 heights, a pruning period of 8, `Kept` of 4)
//! rather than in the sim.

use super::handover_tests::{X, chain};
use super::{tests::*, *};
use crate::state::Peer;
use commonware_runtime::Supervisor as _;
use commonware_storage::{merkle::Location, qmdb::sync::Request};
use commonware_utils::NZU64;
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

/// D-6, the exact pruned floor: X's b is the peer's archive floor and the offer's s its state's
/// sync boundary, both moved by its prune. The peer serves every block down to b and nothing
/// below it, and the handover opens at X.
#[test]
fn handover_at_the_pruned_floor() {
    run(|ctx| async move {
        let chain = chain(&ctx, "floor", true).await;
        let tip = X + 3;
        let (peer, _) = chain.peer.prune_retained(tip, KEPT).await.unwrap();
        let b = peer.archive.floor().unwrap();
        assert!(b > 0, "the prune moved the archive's floor");
        assert!(b <= retention(b, tip, KEPT).b, "b is one R3 allows at X");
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

/// D-6, decision 0034's residual 1: once the peer prunes past an older X, what a sync to that X
/// needs is no longer held: no reply, never an error, so the syncing node waits (D-10 bounds
/// it). A sync to the newer X then succeeds.
#[test]
fn sync_to_a_pruned_x_waits_and_a_newer_x_succeeds() {
    run(|ctx| async move {
        let chain = chain(&ctx, "past", true).await;
        let tip = X + 3;
        let old = 4;
        let old_size = chain.peer.archive.size_at(old).await.unwrap().unwrap();
        let old_start = chain.peer.state.retained().start;
        let (peer, _) = chain.peer.prune_retained(tip, KEPT).await.unwrap();
        let floor = peer.archive.floor().unwrap();
        assert!(floor > old, "the prune passed the older X");
        let at_old = Request::Operations {
            size: Location::new(old_size),
            start: Location::new(old_start),
            max_ops: NZU64!(1),
        };
        assert!(!peer.holds_request(&at_old).await.unwrap());
        assert!(peer.backfill_block(old).await.unwrap().is_none());
        let store = hand_over_from(&ctx, Arc::new(peer), floor, "node").await;
        assert_eq!(store.archive.sizes_held().end, tip + 1);
    });
}
