//! The store task (execution AP3; PR 6 requirement 2).

use super::*;
use crate::block::Block;
use commonware_parallel::Sequential;
use commonware_runtime::Clock as _;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;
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

/// A node's store task on a fresh store from the same genesis.
async fn task(ctx: &deterministic::Context, g: &Genesis) -> Task {
    let store = TestStore::create(ctx.child("node"), &layout("node"), &g.encode())
        .await
        .unwrap();
    let chain = Chain::of(&g.encode()).unwrap();
    let (task, _handle) = StoreTask::spawn(ctx.child("store"), store, chain, first_member(g), None);
    task
}

#[test]
fn store_work_outlives_its_request() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let task = task(&ctx, &g).await;
        // Block 1's certification is sent, then its caller is dropped before the answer.
        let mut first = Box::pin(task.certify(&blocks[0], &[]));
        assert!((&mut first).now_or_never().is_none());
        drop(first);
        // Block 2 certifies on block 1's state alone: the dropped request's work was done.
        let verdict = task.certify(&blocks[1], &[]).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified), "{verdict:?}");
    });
}

#[test]
fn requests_served_in_arrival_order() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let task = task(&ctx, &g).await;
        let second = task.certify(&blocks[1], &[]);
        let first = task.certify(&blocks[0], &[]);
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
        let task = task(&ctx, &g).await;
        assert_eq!(task.committed(), 0);
        task.deliver(&blocks[0]).await.unwrap().unwrap();
        assert_eq!(task.committed(), 1);
        assert_eq!(task.published().tip().header.height, 1);
    });
}

#[test]
fn store_error_stops_the_task() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let task = task(&ctx, &g).await;
        // A finalized block whose state root is wrong is corruption (execution BV3).
        let mut raw = Raw::decode(blocks[0].bytes()).unwrap();
        raw.header.state_root = [9; 32].into();
        let bad = Block::new(raw.encode().unwrap().into(), &first_member(&g)).unwrap();
        assert!(task.deliver(&bad).await.is_err());
        // The task has stopped: every later call is fatal.
        assert!(task.certify(&blocks[0], &[]).await.is_err());
        assert!(task.shared().read().await.is_none());
    });
}

/// The sim's charge counts the blocks a request executed (decision 0041, D-2).
#[cfg(feature = "test-utils")]
#[test]
fn charge_counts_executed_blocks() {
    use commonware_utils::sync::Mutex;
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let store = TestStore::create(ctx.child("node"), &layout("node"), &g.encode())
            .await
            .unwrap();
        let chain = Chain::of(&g.encode()).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let charge: Charge = Arc::new(move |n| {
            log.lock().push(n);
            Box::pin(async {})
        });
        let (task, _) = StoreTask::spawn(
            ctx.child("store"),
            store,
            chain,
            first_member(&g),
            Some(charge),
        );
        // Block 2 alone: its parent is missing, nothing executes. Delivered first: a gap.
        let verdict = task.certify(&blocks[1], &[]).await.unwrap();
        assert!(matches!(verdict, Verdict::Missing { from: 1 }));
        assert!(task.deliver(&blocks[1]).await.unwrap().is_err());
        // Block 2 with block 1 as ancestry executes both; again, it executes nothing.
        let verdict = task.certify(&blocks[1], &blocks[..1]).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified));
        task.certify(&blocks[1], &[]).await.unwrap();
        assert_eq!(*seen.lock(), vec![2]);
    });
}

#[test]
fn queue_never_exceeds_its_bound() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let task = task(&ctx, &g).await;
        // Stall the worker: it takes one request, then waits for the store.
        let shared = task.shared();
        let held = shared.write().await;
        let mut first = Box::pin(task.certify(&blocks[0], &[]));
        assert!((&mut first).now_or_never().is_none());
        ctx.sleep(Duration::from_millis(1)).await;
        // Many callers, each cancelled after one poll.
        for _ in 0..(3 * QUEUE) {
            let mut call = Box::pin(task.certify(&blocks[0], &[]));
            let _ = (&mut call).now_or_never();
        }
        assert!(task.queued() <= QUEUE, "{} queued", task.queued());
        drop(held);
    });
}

#[test]
fn queued_callers_see_the_stop() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = reference(&ctx, &g).await;
        let store = TestStore::create(ctx.child("node"), &layout("node"), &g.encode())
            .await
            .unwrap();
        let chain = Chain::of(&g.encode()).unwrap();
        let (task, handle) =
            StoreTask::spawn(ctx.child("store"), store, chain, first_member(&g), None);
        let mut raw = Raw::decode(blocks[0].bytes()).unwrap();
        raw.header.state_root = [9; 32].into();
        let bad = Block::new(raw.encode().unwrap().into(), &first_member(&g));
        // A block whose state root is wrong but whose body is bound is corruption at delivery.
        let bad = bad.unwrap();
        let shared = task.shared();
        let held = shared.write().await;
        let deliver = task.deliver(&bad);
        let certify = task.certify(&blocks[0], &[]);
        drop(held);
        let (delivered, certified) = futures::join!(deliver, certify);
        assert!(delivered.is_err() && certified.is_err());
        assert!(handle.await.unwrap().is_err());
        assert!(task.shared().read().await.is_none());
    });
}
