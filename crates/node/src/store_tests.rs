//! The store task (execution AP3; PR 6 requirement 2).

use super::*;
use crate::block::Block;
use commonware_parallel::Sequential;
use commonware_runtime::Clock as _;
use commonware_runtime::{Runner as _, deterministic};
use commonware_storage::translator::EightCap;
use commonware_utils::sync::Mutex;
use core::time::Duration;
use futures::FutureExt as _;
use kestrel_consensus::key::ValidatorKey;
use kestrel_execution::store::testing::{TestStore, layout};
use kestrel_execution::store::testing_chain::{context, genesis, leader};
use kestrel_protocol::block::Block as Raw;
use kestrel_protocol::genesis::Genesis;
use kestrel_protocol::header::HeaderM1;

type Task = StoreTask<deterministic::Context, EightCap, Sequential>;

/// The committee's first member (W1's lowest key), which genesis's context names.
fn first_member(g: &Genesis) -> ValidatorKey {
    let admitted = kestrel_execution::genesis::admit(g).unwrap();
    admitted.committee().members()[0].key.clone()
}

/// Blocks 1 and 2, empty, built by a reference store on a four-member genesis.
async fn reference(ctx: &deterministic::Context, g: &Genesis) -> Vec<Block> {
    let chain = Chain::of(&g.encode()).unwrap();
    let mut store = TestStore::create(ctx.child("reference"), &layout("ref"), &g.encode())
        .await
        .unwrap();
    let retained = store.retained(0).await.unwrap().unwrap();
    let mut parent = HeaderM1::decode(&retained.header).unwrap();
    let mut blocks = Vec::new();
    for view in 1..=2 {
        let bytes = context(view, &leader(g, view), &parent.digest());
        let at = parent.timestamp_ms + 250;
        let built;
        (store, built) = store
            .build(&chain, &parent.digest(), &bytes, at, [])
            .await
            .unwrap();
        let built = built.unwrap();
        parent = Raw::decode(&built).unwrap().header;
        blocks.push(Block::new(built.into(), &first_member(g)).unwrap());
    }
    blocks
}

/// A node's store writer on a fresh store from the same genesis, under the root context.
async fn task(
    ctx: &deterministic::Context,
    g: &Genesis,
    charge: Option<Charge>,
) -> (Task, oneshot::Receiver<Fatal>) {
    let store = TestStore::create(ctx.child("node"), &layout("node"), &g.encode())
        .await
        .unwrap();
    let chain = Chain::of(&g.encode()).unwrap();
    StoreTask::new(ctx.child("store"), store, chain, first_member(g), charge)
}

/// A charge of one simulated second a block, logging each count.
fn slow(log: &Arc<Mutex<Vec<u64>>>, ctx: &deterministic::Context) -> Charge {
    let (log, ctx) = (log.clone(), ctx.child("charge"));
    Arc::new(move |n| {
        log.lock().push(n);
        let ctx = ctx.child("sleep");
        Box::pin(async move { ctx.sleep(Duration::from_secs(n)).await })
    })
}

/// Block 1 with its state root changed: bound, but corruption once finalized (execution BV3).
fn corrupt(block: &Block, g: &Genesis) -> Block {
    let mut raw = Raw::decode(block.bytes()).unwrap();
    raw.header.state_root = [9; 32].into();
    Block::new(raw.encode().unwrap().into(), &first_member(g)).unwrap()
}

#[test]
fn store_work_outlives_its_request() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let (task, _) = task(&ctx, &g, None).await;
        // Block 1's certification starts, then its caller is dropped before the answer.
        let mut first = Box::pin(task.certify(&blocks[0], &[], 1));
        assert!((&mut first).now_or_never().is_none());
        drop(first);
        // Block 2 certifies on block 1's state alone: the dropped request's work was done.
        let verdict = task.certify(&blocks[1], &[], 2).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified), "{verdict:?}");
    });
}

/// Ported from the sim's `worker_outlives_an_aborted_request` (Codex 2d3 round 1; #68): a
/// request whose task is aborted mid-charge, as consensus drops a verification past its timeout.
/// The work, a child of the node's context and not the caller's, keeps the store for the whole
/// charge, then leaves it usable and holding the block.
#[test]
fn worker_outlives_an_aborted_request() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let log = Arc::new(Mutex::new(Vec::new()));
        let (task, _) = task(&ctx, &g, Some(slow(&log, &ctx))).await;
        let requester = ctx.child("verify").spawn({
            let (task, block) = (task.clone(), blocks[0].clone());
            move |_| async move {
                let _ = task.certify(&block, &[], 1).await;
            }
        });
        ctx.sleep(Duration::from_millis(500)).await;
        requester.abort();
        ctx.sleep(Duration::from_millis(400)).await;
        assert!(task.shared().try_write().is_err(), "the charge ended early");
        ctx.sleep(Duration::from_millis(200)).await;
        assert!(task.shared().try_write().is_ok());
        assert_eq!(*log.lock(), vec![1]);
        // The store holds block 1: block 2 certifies on it alone.
        let verdict = task.certify(&blocks[1], &[], 2).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified), "{verdict:?}");
    });
}

#[test]
fn requests_served_in_arrival_order() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let (task, _) = task(&ctx, &g, None).await;
        let second = task.certify(&blocks[1], &[], 2);
        let first = task.certify(&blocks[0], &[], 1);
        let (second, first) = futures::join!(second, first);
        // Block 2 arrived first, before block 1's state existed.
        assert!(matches!(second.unwrap(), Verdict::Missing { from: 1 }));
        assert!(matches!(first.unwrap(), Verdict::Certified));
    });
}

#[test]
fn delivery_commits_and_publishes() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let (task, _) = task(&ctx, &g, None).await;
        assert_eq!(task.committed(), 0);
        task.deliver(&blocks[0]).await.unwrap().unwrap();
        assert_eq!(task.committed(), 1);
        assert_eq!(task.published().tip().header.height, 1);
    });
}

/// A store error stops the node: the signal fires once, the slot stays empty, a request waiting
/// for the lock gets `Fatal`, and a later request gets `Fatal` at once, without waiting.
#[test]
fn store_error_stops_the_store() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let (task, stop) = task(&ctx, &g, None).await;
        let bad = corrupt(&blocks[0], &g);
        let shared = task.shared();
        let held = shared.write().await;
        let deliver = task.deliver(&bad);
        let waiting = task.certify(&blocks[0], &[], 1);
        drop(held);
        let (delivered, waited) = futures::join!(deliver, waiting);
        assert!(delivered.is_err() && waited.is_err());
        assert!(stop.await.is_ok(), "the stop signal fired");
        assert!(task.shared().read().await.is_none());
        let later = task.certify(&blocks[0], &[], 1).now_or_never();
        assert!(matches!(later, Some(Err(Fatal(_)))), "{later:?}");
    });
}

/// The sim's charge is the store's own count of the blocks a request executed (D-2).
#[test]
fn charge_counts_executed_blocks() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let log = Arc::new(Mutex::new(Vec::new()));
        let (task, _) = task(&ctx, &g, Some(slow(&log, &ctx))).await;
        // Refused before executing: a missing parent, and a delivery gap.
        let verdict = task.certify(&blocks[1], &[], 2).await.unwrap();
        assert!(matches!(verdict, Verdict::Missing { from: 1 }));
        assert!(task.deliver(&blocks[1]).await.unwrap().is_err());
        assert!(log.lock().is_empty());
        // Block 2 with block 1 as ancestry executes both; again, from the cache, nothing.
        let verdict = task.certify(&blocks[1], &blocks[..1], 2).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified));
        task.certify(&blocks[1], &[], 2).await.unwrap();
        assert_eq!(*log.lock(), vec![2]);
        // A rebuild of block 2: the fill executes, its certification is a cache hit.
        let parent = blocks[0].header();
        let bytes = context(2, &leader(&g, 2), &parent.digest());
        let rebuilt = task
            .build(
                parent.digest(),
                bytes,
                parent.timestamp_ms + 250,
                Vec::new(),
                2,
            )
            .await
            .unwrap();
        assert!(matches!(&rebuilt, Built::Block(b) if b.bytes() == blocks[1].bytes()));
        assert_eq!(*log.lock(), vec![2, 1]);
        // Delivering a cached block, then certifying it with ancestry, executes nothing.
        task.deliver(&blocks[0]).await.unwrap().unwrap();
        task.certify(&blocks[0], &blocks[..1], 1).await.unwrap();
        assert_eq!(*log.lock(), vec![2, 1]);
    });
}

/// AP7: the slot stays with a request's work until it ends, even after its caller is aborted,
/// and then goes to the newest waiting view, not the first to arrive.
#[test]
fn slot_held_until_detached_work_ends() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let log = Arc::new(Mutex::new(Vec::new()));
        let (task, _) = task(&ctx, &g, Some(slow(&log, &ctx))).await;
        let aborted = ctx.child("a").spawn({
            let (task, block) = (task.clone(), blocks[0].clone());
            move |_| async move {
                let _ = task.certify(&block, &[], 5).await;
            }
        });
        ctx.sleep(Duration::from_millis(500)).await;
        aborted.abort();
        ctx.sleep(Duration::from_millis(100)).await;
        let done = Arc::new(Mutex::new(Vec::new()));
        for (name, view) in [("stale", 3), ("current", 9)] {
            let (task, block, done) = (task.clone(), blocks[1].clone(), done.clone());
            ctx.child("r").spawn(move |_| async move {
                let verdict = task.certify(&block, &[], view).await.unwrap();
                assert!(matches!(verdict, Verdict::Certified), "{verdict:?}");
                done.lock().push(name);
            });
            ctx.sleep(Duration::from_millis(10)).await;
        }
        ctx.sleep(Duration::from_millis(250)).await;
        assert!(
            done.lock().is_empty(),
            "the aborted request's work still holds the slot"
        );
        ctx.sleep(Duration::from_secs(2)).await;
        assert_eq!(*done.lock(), vec!["current", "stale"]);
    });
}

/// AP7: a request whose view is finalized while it waits for the lock never runs.
#[test]
fn finalized_view_rechecked_at_start() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let log = Arc::new(Mutex::new(Vec::new()));
        let (task, _) = task(&ctx, &g, Some(slow(&log, &ctx))).await;
        let shared = task.shared();
        let held = shared.write().await;
        let mut waiting = Box::pin(task.certify(&blocks[0], &[], 4));
        assert!(
            waiting.as_mut().now_or_never().is_none(),
            "has the slot, waits for the lock"
        );
        task.finalized(5);
        drop(held);
        assert!(matches!(waiting.await.unwrap(), Verdict::Stale));
        assert!(log.lock().is_empty(), "nothing ran");
        assert!(!task.holds(&blocks[0].header().digest()).await.unwrap());
        assert!(matches!(
            task.certify(&blocks[0], &[], 5).await.unwrap(),
            Verdict::Stale
        ));
    });
}
