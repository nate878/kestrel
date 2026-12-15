//! Serving a sync (storage Y6, network C3; decision 0053, D-2).

use super::key::{Blocks, Key, Pins, Tip, VALUE_MAX, block_size};
use super::serve::{Lookup, SERVES_MAX, Serving};
use crate::proofs::Shared;
use commonware_codec::{DecodeExt as _, Encode as _};
use commonware_parallel::Sequential;
use commonware_resolver::p2p::Producer as _;
use commonware_runtime::{Clock as _, Spawner as _, Supervisor as _};
use commonware_storage::{merkle::Location, qmdb::sync::Request, translator::EightCap};
use commonware_utils::{NZU64, sync::AsyncRwLock};
use core::time::Duration;
use futures::FutureExt as _;
use kestrel_execution::store::testing::{
    Ctx, Spec, TestStore, build, build_custom, extend, layout, linear, run,
};
use kestrel_execution::store::{Block, MAX_RECEIPTS};
use kestrel_protocol::header::HEADER_MAX;
use std::sync::Arc;

type TestShared = Shared<Ctx, EightCap, Sequential>;

/// A store committed from genesis through every block, shared as the node shares it.
async fn shared(ctx: &Ctx, blocks: &[Block]) -> TestShared {
    let store = TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
        .await
        .unwrap();
    Arc::new(AsyncRwLock::new(Some(extend(store, &blocks[1..]).await)))
}

fn lookup(finalization: Option<Vec<u8>>) -> Lookup {
    Arc::new(move |_| {
        let finalization = finalization.clone();
        async move { finalization }.boxed()
    })
}

/// D-2: at most `SERVES_MAX` serves at once. While a commit holds the store, four requests
/// wait and a fifth gets CW's error reply at once; the four are answered once it ends, and the
/// slots are free again.
#[test]
fn sync_serving_bounded() {
    run(|ctx| async move {
        let blocks = build(&ctx, "bounded", &linear(3)).await;
        let store = shared(&ctx, &blocks).await;
        let mut serving = Serving::new(ctx.child("sync"));
        let _halted = serving.publish(store.clone(), lookup(None));
        let key = Key::Blocks { top: 3, count: 2 };

        let commit = store.write().await;
        let waiting: Vec<_> = (0..SERVES_MAX)
            .map(|_| serving.produce(key.clone()))
            .collect();
        ctx.sleep(Duration::from_millis(10)).await;
        assert_eq!(serving.in_flight(), SERVES_MAX);
        assert!(serving.produce(key.clone()).await.is_err());
        drop(commit);

        for reply in waiting {
            let blocks = Blocks::decode(reply.await.unwrap()).unwrap();
            assert_eq!(blocks.0.len(), 2);
        }
        ctx.sleep(Duration::from_millis(10)).await;
        assert_eq!(serving.in_flight(), 0);
        assert!(serving.produce(key).await.is_ok());
    });
}

/// Y6: the offer needs marshal's finalization of the tip; without it, no reply. With it, the
/// tip's header, the offer read with it and the finalization.
#[test]
fn offer_needs_the_tips_finalization() {
    run(|ctx| async move {
        let blocks = build(&ctx, "offer", &linear(3)).await;
        let store = shared(&ctx, &blocks).await;

        let mut busy = Serving::new(ctx.child("busy"));
        let _halted = busy.publish(store.clone(), lookup(None));
        assert!(busy.produce(Key::Offer).await.is_err());

        let finalization = vec![0xf1; 100];
        let mut serving = Serving::new(ctx.child("sync"));
        let _halted = serving.publish(store.clone(), lookup(Some(finalization.clone())));
        let tip = Tip::decode(serving.produce(Key::Offer).await.unwrap()).unwrap();
        let slot = store.read().await;
        let (header, offer) = slot.as_ref().unwrap().sync_offer().await.unwrap();
        assert_eq!(header.height, 3);
        assert_eq!(tip.header, blocks[3].header);
        assert_eq!(tip.offer.root, offer.root);
        assert_eq!(tip.offer.range, offer.range);
        assert_eq!(tip.finalization, finalization);
    });
}

/// Y6.4, D-3: a blocks reply holds the retained blocks from `top` down, newest first, at most
/// `count`, cut where the next block would pass the frame. Blocks not retained end it.
#[test]
fn blocks_reply_cut_to_fit() {
    run(|ctx| async move {
        let widest = |parent: usize, seed: u64| Spec {
            receipts: vec![[1; 132]; MAX_RECEIPTS],
            header_len: HEADER_MAX,
            ..Spec::seeded(parent, seed)
        };
        let specs = (0..=25)
            .map(|i: usize| widest(i.saturating_sub(1), i as u64))
            .collect();
        let blocks = build_custom(&ctx, "widest", specs).await;
        let store = shared(&ctx, &blocks).await;
        let mut serving = Serving::new(ctx.child("sync"));
        let _halted = serving.publish(store, lookup(None));

        let reply = serving.produce(Key::Blocks {
            top: 25,
            count: 256,
        });
        let reply = reply.await.unwrap();
        assert!(reply.len() <= VALUE_MAX);
        let served = Blocks::decode(reply).unwrap().0;
        let heights: Vec<usize> = (0..served.len()).map(|i| 25 - i).collect();
        for (block, height) in served.iter().zip(&heights) {
            assert_eq!(block.header, blocks[*height].header);
        }
        // The next block would not have fitted.
        let next = &blocks[25 - served.len()];
        let next = kestrel_execution::store::Retained {
            header: next.header.clone(),
            receipts: next.receipts.clone(),
        };
        let mut over = served.clone();
        over.push(next);
        assert!(Blocks(over).encode().len() > VALUE_MAX);
        assert!(served.len() > 1 && served.len() < 26, "{}", served.len());
        assert!(block_size(&served[0]) > 50_000);

        let three = serving.produce(Key::Blocks { top: 25, count: 3 });
        assert_eq!(Blocks::decode(three.await.unwrap()).unwrap().0.len(), 3);
        let bottom = serving.produce(Key::Blocks { top: 2, count: 256 });
        assert_eq!(Blocks::decode(bottom.await.unwrap()).unwrap().0.len(), 3);
        let above = serving.produce(Key::Blocks { top: 26, count: 4 });
        assert!(above.await.is_err());
    });
}

/// Before the store is published, every request gets CW's error reply. A request the member
/// cannot answer gets none either, and never stops the node: pins past the history, a state
/// request past the database.
#[test]
fn no_store_no_reply() {
    run(|ctx| async move {
        let mut unpublished: Serving<Ctx, EightCap, Sequential> = Serving::new(ctx.child("early"));
        assert!(unpublished.produce(Key::Offer).await.is_err());
        assert!(unpublished.produce(Key::Pins(0)).await.is_err());

        let blocks = build(&ctx, "refused", &linear(3)).await;
        let store = shared(&ctx, &blocks).await;
        let mut serving = Serving::new(ctx.child("sync"));
        let mut halted = serving.publish(store.clone(), lookup(None));
        assert!(serving.produce(Key::Pins(1_000)).await.is_err());
        let past = Request::Operations {
            size: Location::new(1 << 40),
            start: Location::new(0),
            max_ops: NZU64!(1),
        };
        assert!(serving.produce(Key::State(past)).await.is_err());
        // A size whose last operation is not a commit: no reply.
        let (_, offer) = store
            .read()
            .await
            .as_ref()
            .unwrap()
            .sync_offer()
            .await
            .unwrap();
        let short = Request::Operations {
            size: Location::new(offer.range.end - 1),
            start: Location::new(offer.range.start),
            max_ops: NZU64!(1),
        };
        assert!(serving.produce(Key::State(short)).await.is_err());
        let backwards = Request::Operations {
            size: Location::new(offer.range.end),
            start: Location::new(offer.range.end),
            max_ops: NZU64!(1),
        };
        assert!(serving.produce(Key::State(backwards)).await.is_err());
        assert!(
            serving
                .produce(Key::Blocks { top: 4, count: 1 })
                .await
                .is_err()
        );
        let pins = Pins::decode(serving.produce(Key::Pins(2)).await.unwrap()).unwrap();
        assert!(!pins.0.is_empty());
        let stopped = halted.try_recv().ok().map(|stop| stop.to_string());
        assert_eq!(stopped, None, "a peer's request never stops the node");

        // A failed commit leaves the slot empty: no reply.
        store.write().await.take();
        assert!(serving.produce(Key::Pins(2)).await.is_err());
    });
}

/// Y6.2: the state check and the serve read the store under one read lock. A writer (a commit
/// or a prune) that asks for the store after the check waits until the serve has answered, so a
/// prune can never turn a checked request into a failed read that stops the node.
#[test]
fn prune_waits_for_a_checked_serve() {
    use commonware_utils::sync::AsyncMutex;
    use core::sync::atomic::{AtomicBool, Ordering};
    run(|ctx| async move {
        let blocks = build(&ctx, "interleaved", &linear(3)).await;
        let store = shared(&ctx, &blocks).await;
        let mut serving = Serving::new(ctx.child("sync"));
        let gate: super::serve::Gate = Arc::new(AsyncMutex::new(()));
        serving.gate = Some(gate.clone());
        let mut halted = serving.publish(store.clone(), lookup(None));
        let (_, offer) = store
            .read()
            .await
            .as_ref()
            .unwrap()
            .sync_offer()
            .await
            .unwrap();
        let request = Request::Operations {
            size: Location::new(offer.range.end),
            start: Location::new(offer.range.start),
            max_ops: NZU64!(1),
        };

        let held = gate.lock().await;
        let reply = serving.produce(Key::State(request));
        ctx.sleep(Duration::from_millis(10)).await;
        let wrote = Arc::new(AtomicBool::new(false));
        let writer = ctx.child("prune").spawn({
            let (store, wrote) = (store.clone(), wrote.clone());
            move |_| async move {
                let _exclusive = store.write().await;
                wrote.store(true, Ordering::Release);
            }
        });
        ctx.sleep(Duration::from_millis(10)).await;
        assert!(
            !wrote.load(Ordering::Acquire),
            "the writer came between check and serve"
        );
        drop(held);
        assert!(reply.await.is_ok());
        writer.await.unwrap();
        assert!(wrote.load(Ordering::Acquire));
        assert!(halted.try_recv().is_err());
    });
}
