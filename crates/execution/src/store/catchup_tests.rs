//! G5 catch-up: a finalized block delivered by consensus is executed, certified and committed,
//! idempotently; and Q3's proposer roots.

use super::{tests::*, *};
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};

async fn created(ctx: &Ctx, blocks: &[Block]) -> TestStore {
    TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
        .await
        .unwrap()
}

#[test]
fn deliver_commits_in_height_order_and_is_idempotent() {
    run(|ctx| async move {
        // A line of 7, and a sibling of block 5.
        let mut specs = linear(7);
        specs.push((4, 1_005));
        let blocks = build(&ctx, "ref", &specs).await;
        let mut store = created(&ctx, &blocks).await;
        for b in &blocks[1..6] {
            store = deliver(store, b).await;
        }
        // Duplicates of committed blocks are acknowledged and change nothing.
        for i in [3, 5] {
            let (s, verdict) = store.deliver(blocks[i].clone()).await.unwrap();
            assert!(verdict.is_ok(), "{i}");
            store = s;
            assert_eq!(store.published().tip().header, header(&blocks[5]));
        }
        // Out of height order is refused.
        let (store, verdict) = store.deliver(blocks[7].clone()).await.unwrap();
        assert!(matches!(verdict, Err(Reject::Height)));
        // An already certified block is committed without being certified again.
        let store = certify(store, &blocks[6]).await;
        let store = deliver(store, &blocks[6]).await;
        // A different block at a committed height contradicts finality.
        assert!(matches!(
            store.deliver(blocks[8].clone()).await,
            Err(Error::Corrupt(_))
        ));
    });
}

/// G5 step 2 comes first: a gap is refused whatever its body. Inside the acknowledgement
/// window, a committed header with another body halts (G1's body check).
#[test]
fn delivery_refuses_a_gap_before_its_body() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(4)).await;
        let mut store = created(&ctx, &blocks).await;
        for b in &blocks[1..3] {
            store = deliver(store, b).await;
        }
        let other = |b: &Block| {
            let mut b = b.clone();
            b.receipts.push(core::array::from_fn(|k| u8::from(k == 0)));
            b
        };
        let (store, verdict) = store.deliver(other(&blocks[4])).await.unwrap();
        assert!(matches!(verdict, Err(Reject::Height)));
        assert!(matches!(
            store.deliver(other(&blocks[2])).await,
            Err(Error::Corrupt(_))
        ));
    });
}

/// Delivery that stops after the commit (before marshal's acknowledgement) or after the WAL
/// write: the redelivered block is acknowledged or committed on restart.
#[test]
fn deliver_after_crash_before_ack() {
    for point in [Point::AfterWal, Point::AfterPublish] {
        let (_, checkpoint) =
            deterministic::Runner::default().start_and_recover(|ctx| async move {
                let blocks = build(&ctx, "ref", &linear(4)).await;
                let mut store = created(&ctx, &blocks).await;
                for b in &blocks[1..3] {
                    store = deliver(store, b).await;
                }
                store.hooks.stop = Some(point);
                assert!(store.deliver(blocks[3].clone()).await.is_err());
            });
        deterministic::Runner::from(checkpoint).start(|ctx| async move {
            let blocks = build(&ctx, "ref2", &linear(4)).await;
            let store = TestStore::open(ctx.child("open"), &layout("node"))
                .await
                .unwrap();
            let store = deliver(store, &blocks[3]).await;
            let store = deliver(store, &blocks[4]).await;
            assert_eq!(tip_height(&store), 4, "{point:?}");
        });
    }
}

/// Marshal delivers again up to `MAX_PENDING_ACKS` committed blocks below the tip, and the tip:
/// each is answered with nothing changed. A different block at such a height, or any block
/// below the window, halts the node (G5 step 1, Review Focus 5).
#[test]
fn deliver_duplicates_in_ack_window() {
    run(|ctx| async move {
        // genesis ← 1 ← … ← 7, and 3 ← 4b.
        let mut specs = linear(7);
        specs.push((3, 1_004));
        let blocks = build(&ctx, "ref", &specs).await;
        let mut store = created(&ctx, &blocks).await;
        for b in &blocks[1..=7] {
            store = deliver(store, b).await;
        }
        let before = (
            store.state().root(),
            store.history().leaves(),
            store.wal.oldest(),
            store.wal.newest(),
        );
        assert_eq!(7 - MAX_PENDING_ACKS, 3);
        for b in &blocks[3..=7] {
            let (s, verdict) = store.deliver(b.clone()).await.unwrap();
            store = s;
            assert!(verdict.is_ok(), "{}", header(b).height);
        }
        let after = (
            store.state().root(),
            store.history().leaves(),
            store.wal.oldest(),
            store.wal.newest(),
        );
        assert_eq!(after, before);
        assert_eq!(tip_height(&store), 7);
        drop(store);
        for (label, b) in [("sibling", &blocks[8]), ("below", &blocks[2])] {
            let store = TestStore::open(ctx.child(label), &layout("node"))
                .await
                .unwrap();
            assert!(
                matches!(store.deliver(b.clone()).await, Err(Error::Corrupt(_))),
                "{label}"
            );
        }
    });
}

fn roots_of(b: &Block) -> Roots {
    let h = header(b);
    Roots {
        height: h.height,
        state_root: h.state_root,
        receipts_root: h.receipts_root,
        history_root: h.history_root,
    }
}

async fn propose(store: &TestStore, parent: Digest, b: &Block) -> Result<Roots, Reject> {
    store
        .propose(&parent, &b.changes, &b.receipts)
        .await
        .unwrap()
}

/// `propose` gives the roots the next block's header must carry, on the applied tip or on a
/// certified parent, and writes nothing.
#[test]
fn propose_gives_the_roots_a_block_must_carry() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let store = created(&ctx, &blocks).await;
        let roots = propose(&store, digest(&blocks[0]), &blocks[1])
            .await
            .unwrap();
        assert_eq!(roots, roots_of(&blocks[1]));
        // Nothing was written: block 1 still certifies, and block 2 proposes on it.
        let store = certify(store, &blocks[1]).await;
        let roots = propose(&store, digest(&blocks[1]), &blocks[2])
            .await
            .unwrap();
        assert_eq!(roots, roots_of(&blocks[2]));
        assert!(matches!(
            propose(&store, Digest::from([5; 32]), &blocks[2]).await,
            Err(Reject::MissingAncestry { from: 1 })
        ));
    });
}

/// A finalized block at the next height whose parent is not the committed block contradicts
/// finality.
#[test]
fn deliver_halts_off_the_committed_chain() {
    run(|ctx| async move {
        // genesis ← 1 ← 2, 1 ← 2b ← 3b.
        let blocks = build(
            &ctx,
            "ref",
            &[(0, 0), (0, 1), (1, 2), (1, 1_002), (3, 1_003)],
        )
        .await;
        let store = created(&ctx, &blocks).await;
        let store = deliver(store, &blocks[1]).await;
        let store = deliver(store, &blocks[2]).await;
        assert!(matches!(
            store.deliver(blocks[4].clone()).await,
            Err(Error::Corrupt(_))
        ));
    });
}

/// R3 keeps G5's acknowledgement window: after a prune past the tip, and across a restart,
/// every block in it is answered again, also once the prune removes the section below the
/// window's oldest block; the block below the window halts the node (G5 step 1, R3).
#[test]
fn redelivery_after_prune_keeps_the_window() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(12)).await;
        let mut store = created(&ctx, &blocks).await;
        for b in &blocks[1..=10] {
            store = deliver(store, b).await;
        }
        // Pruning periods of eight heights in tests: the window 6 … 10 starts in the first
        // period, so nothing is pruned, where keeping only the tip's parent would prune below 8.
        let (store, kept) = store.prune_retained(100).await.unwrap();
        assert_eq!(kept.b, 6);
        assert_eq!(store.retained_from(), Some(0));
        let mut store = store;
        for b in &blocks[6..=10] {
            let (s, verdict) = store.deliver(b.clone()).await.unwrap();
            store = s;
            assert!(verdict.is_ok(), "{}", header(b).height);
        }
        drop(store);
        let mut store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        for b in &blocks[6..=10] {
            let (s, verdict) = store.deliver(b.clone()).await.unwrap();
            store = s;
            assert!(verdict.is_ok(), "{}", header(b).height);
        }
        // At tip 12 the window starts at 8, a period start: the prune removes 0 … 7.
        let store = extend(store, &blocks[11..13]).await;
        let (mut store, kept) = store.prune_retained(100).await.unwrap();
        assert_eq!(kept.b, 8);
        assert_eq!(store.retained_from(), Some(8));
        for b in &blocks[8..=12] {
            let (s, verdict) = store.deliver(b.clone()).await.unwrap();
            store = s;
            assert!(verdict.is_ok(), "{}", header(b).height);
        }
        assert!(matches!(
            store.deliver(blocks[7].clone()).await,
            Err(Error::Corrupt(_))
        ));
    });
}

/// A finalized block's changes and receipts must be the ones its roots commit to. Delivered
/// under the header of a cached state with another payload, it is executed again and halts the
/// node before the WAL; with no cached state, after a restart, it halts the node too. The
/// certified block then commits (G2 step 1, G5 step 3).
#[test]
fn delivered_payload_checked_against_its_roots() {
    for case in ["changes", "receipts"] {
        run(move |ctx| async move {
            let blocks = build(&ctx, "ref", &linear(2)).await;
            let mut bad = blocks[1].clone();
            match case {
                "changes" => bad.changes = changes(999),
                _ => bad.receipts = block_receipts(999),
            }
            assert_eq!(digest(&bad), digest(&blocks[1]));
            let store = certify(created(&ctx, &blocks).await, &blocks[1]).await;
            assert!(
                matches!(store.deliver(bad.clone()).await, Err(Error::Corrupt(_))),
                "{case}: cached"
            );
            let store = TestStore::open(ctx.child("open"), &layout("node"))
                .await
                .unwrap();
            assert_eq!(tip_height(&store), 0, "{case}");
            assert_eq!(store.wal.newest(), Some(0), "{case}");
            assert!(
                matches!(store.deliver(bad.clone()).await, Err(Error::Corrupt(_))),
                "{case}: executed again"
            );
            let store = TestStore::open(ctx.child("open2"), &layout("node"))
                .await
                .unwrap();
            let store = extend(store, &blocks[1..3]).await;
            assert_eq!(tip_height(&store), 2, "{case}");
        });
    }
}
