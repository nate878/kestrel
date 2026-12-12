//! Y5 step 0: the handover's staging marker. What an unfinished handover left is reused only
//! under the storage format that wrote it; under another, or with no marker, every partition a
//! handover writes is removed unread, so it is never opened.

use super::{handover::Step, handover_tests::*, tests::*, *};
use crate::state::{PINNED, State};
use commonware_parallel::Sequential;
use commonware_runtime::{Blob as _, Runner as _, Storage as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;

/// Every partition a handover writes besides the configuration partition, after the node's
/// prefix, as the spec lists them (Y5 step 0).
const LEFTOVERS: [&str; 16] = [
    "state-merkle",
    "state-log_data",
    "state-log_offsets",
    "state-log_offsets-blobs",
    "state-log_offsets-metadata",
    "state-grafted",
    "archive-sections",
    "archive-keys",
    "archive-values",
    "archive-floor",
    "history-nodes",
    "history-nodes-blobs",
    "history-nodes-metadata",
    "history-pins",
    "wal",
    "boundary",
];

/// Another storage format's ID: only the history journal's blob differs.
fn another_format() -> [u8; 32] {
    let mut other = PINNED.clone();
    other.history_blob += 1;
    other.id()
}

/// Sets or clears the node directory's staging marker.
async fn set_marker(ctx: &Ctx, id: Option<[u8; 32]>) {
    State::<Ctx, EightCap, Sequential>::set_staging(ctx.child("marker"), "node", id).await;
}

/// A handover to X from b stopped once every store but the ID is written.
async fn stopped(ctx: &Ctx, chain: &Chain) {
    let stopped = hand_over(ctx, chain, X, B, Some(Step::Boundary), "a").await;
    assert!(
        matches!(stopped, Err(Error::HandoverStopped(Step::Boundary))),
        "{:?}",
        stopped.err()
    );
}

/// Overwrites every byte of every leftover blob, so any store that opened one would stop.
async fn fill_with_garbage(ctx: &Ctx) {
    let mut filled = 0;
    for suffix in LEFTOVERS {
        let partition = format!("node-{suffix}");
        for name in ctx.scan(&partition).await.unwrap_or_default() {
            let (blob, len) = ctx.open(&partition, &name).await.unwrap();
            let garbage = vec![0xA5; len.max(64) as usize];
            blob.write_at(0, garbage, Default::default()).await.unwrap();
            blob.sync().await.unwrap();
            filled += 1;
        }
    }
    assert!(filled > 0, "the stopped handover left nothing");
}

#[test]
fn handover_discards_another_formats_leftovers() {
    // A complete run for this X and b, under another format's marker or none: nothing is
    // reused, so every block is fetched again.
    for marker in [Some(another_format()), None] {
        run(|ctx| async move {
            let chain = chain(&ctx, "stale", false).await;
            stopped(&ctx, &chain).await;
            set_marker(&ctx, marker).await;
            let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
            assert_eq!(responses, responses_for(X, B), "marker {marker:?}");
            assert_handed_over(&ctx, store, &chain, X, B).await;
        });
    }
    // Leftovers no store can open, under another format's marker: never opened.
    run(|ctx| async move {
        let chain = chain(&ctx, "garbage", false).await;
        stopped(&ctx, &chain).await;
        set_marker(&ctx, Some(another_format())).await;
        fill_with_garbage(&ctx).await;
        let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
        assert_eq!(responses, responses_for(X, B));
        assert_handed_over(&ctx, store, &chain, X, B).await;
    });
}

/// After a stale-marker `begin`, storage is byte for byte what a fresh `begin` leaves beside
/// the same peers: every partition the stopped handover wrote is gone.
#[test]
fn handover_removes_every_leftover() {
    let begin = |ctx: Ctx, chain: Chain| async move {
        let x = header(&chain.blocks[X as usize]);
        let handover = Handover::begin(ctx.child("handover"), &layout("node"), x, B).await;
        drop(handover.unwrap());
        ctx.storage_audit()
    };
    let stale = deterministic::Runner::default().start(|ctx| async move {
        let chain = chain(&ctx, "audit", false).await;
        stopped(&ctx, &chain).await;
        set_marker(&ctx, Some(another_format())).await;
        begin(ctx, chain).await
    });
    let fresh = deterministic::Runner::default().start(|ctx| async move {
        let chain = chain(&ctx, "audit", false).await;
        // The peer's state the stopped handover synced from, as it left it.
        drop(peer_state(&ctx, &chain, X, "a").await);
        begin(ctx, chain).await
    });
    assert_eq!(stale, fresh);
}
