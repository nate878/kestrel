//! R3, M3: retention pruning runs at most once per archive section, which bounds Commonware's
//! persisted MMR pins (one entry per prune, never removed: an upstream issue), a prune
//! interrupted between the two stores, in either order, reopens and completes, and retention is
//! capped at `SPAN_MAX` heights.

use super::{
    serve::Expired,
    serve_tests::{committed, receipt, receipts_verify},
    tests::*,
    *,
};
use commonware_runtime::Supervisor as _;
use commonware_storage::metadata::{Config as MetadataConfig, Metadata};
use commonware_utils::sequence::prefixed_u64::U64;

/// CW's key prefix for a pinned node in the history MMR's metadata (`merkle/persisted/full.rs`).
const NODE_PREFIX: u8 = 0;

/// The pinned-node entries the history MMR has persisted.
async fn history_pins(ctx: &Ctx) -> usize {
    let cfg = MetadataConfig {
        partition: "node-history-pins".into(),
        codec_config: ((0..).into(), ()),
    };
    let pins = Metadata::<_, U64, Vec<u8>>::init(ctx.child("pins"), cfg)
        .await
        .unwrap();
    pins.keys().filter(|k| k.prefix() == NODE_PREFIX).count()
}

async fn reopen(ctx: &Ctx, label: &'static str) -> TestStore {
    TestStore::open(ctx.child(label), &layout("node"), &BTreeMap::new())
        .await
        .unwrap()
        .0
}

/// Pruning requested after every block writes at most one pin entry per pruning period passed
/// (an epoch from M3), plus one, not one per block or per archive section.
#[test]
fn repeated_pruning_bounds_history_pins() {
    const TIP: u64 = 32;
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(TIP)).await;
        let mut store = committed(&ctx, &blocks, 0).await;
        for b in &blocks[1..] {
            store = extend(store, std::slice::from_ref(b)).await;
            let tip = tip_height(&store);
            store = store.prune_retained(tip).await.unwrap().0;
        }
        // The tip's parent is kept, so the last prune is at its period start.
        assert_eq!(
            store.archive.floor(),
            Some((TIP - 1) / PRUNE_PERIOD * PRUNE_PERIOD)
        );
        drop(store);
        let pins = history_pins(&ctx).await;
        assert!(
            pins <= (TIP / PRUNE_PERIOD + 1) as usize,
            "{pins} pin entries"
        );
        let store = reopen(&ctx, "open").await;
        assert!(receipts_verify(&receipt(&store, TIP).await, TIP));
    });
}

/// A prune stopped part-way reopens: with only the floor raised, with the archive pruned and
/// not the history MMR (this store's order), and with the history MMR pruned and not the
/// archive (the other order). Each retained block either verifies or is expired, and the next
/// prune completes it.
#[test]
fn interrupted_prune_reopens() {
    for case in ["floor only", "archive first", "history first"] {
        run(move |ctx| async move {
            let blocks = build(&ctx, "ref", &linear(11)).await;
            let mut store = committed(&ctx, &blocks, 9).await;
            match case {
                "floor only" => store.archive = store.archive.set_floor(8).await.unwrap(),
                "archive first" => store.archive = store.archive.prune(8).await.unwrap(),
                _ => store.history = store.history.prune(8).await.unwrap(),
            }
            drop(store);
            let store = reopen(&ctx, "open").await;
            for h in 0..=9 {
                match store.receipt_inputs(h).await.unwrap() {
                    Ok(inputs) => assert!(receipts_verify(&inputs, h), "{case}: block {h}"),
                    Err(Expired) => assert!(h < 8, "{case}: block {h} expired"),
                }
            }
            let store = store.prune_retained(9).await.unwrap().0;
            let store = extend(store, &blocks[10..12]).await;
            drop(store);
            let store = reopen(&ctx, "open2").await;
            assert_eq!(store.retained_from(), Some(8), "{case}");
            assert_eq!(store.history.oldest(), 8, "{case}");
            for h in 8..=11 {
                assert!(
                    receipts_verify(&receipt(&store, h).await, h),
                    "{case}: block {h}"
                );
            }
            assert_eq!(store.receipt_inputs(7).await.unwrap().err(), Some(Expired));
        });
    }
}

/// R3's cap: b is raised to tip + 1 − `SPAN_MAX`, so b … tip is at most `SPAN_MAX` heights, and
/// the raise is reported for the node's alarm. A chain shorter than the cap is never raised. b at
/// or past the tip is lowered to the tip's parent, so a syncing node's range b … X − 1 is never
/// empty (Y2), and stays 0 at genesis.
#[test]
fn retention_capped_at_span_max() {
    let tip = SPAN_MAX + 9;
    let lowest = 10;
    let kept = |b, capped| Retention { b, capped };
    assert_eq!(retention(0, tip), kept(lowest, true));
    assert_eq!(retention(lowest - 1, tip), kept(lowest, true));
    assert_eq!(retention(lowest, tip), kept(lowest, false));
    assert_eq!(retention(lowest + 1, tip), kept(lowest + 1, false));
    assert_eq!(retention(tip + 5, tip), kept(tip - 1, false));
    assert_eq!(retention(tip, tip), kept(tip - 1, false));
    assert_eq!(retention(tip - 1, tip), kept(tip - 1, false));
    assert_eq!(retention(5, 0), kept(0, false));
    assert_eq!(retention(5, 1), kept(0, false));
    for tip in [0, 7, SPAN_MAX - 1] {
        assert_eq!(retention(0, tip), kept(0, false), "tip {tip}");
    }
    assert_eq!(retention(0, SPAN_MAX), kept(1, true));
    assert_eq!(retention(0, u64::MAX), kept(u64::MAX - SPAN_MAX + 1, true));
    // A syncing node's span at X is at most SPAN_MAX (Y5 step 8).
    assert_eq!(tip - retention(0, tip).b + 1, SPAN_MAX);
}

/// A store at tip 32 with a cap of 16 heights for the test (P = 8): b = 0 is raised to 17 and
/// reported, and both stores are pruned at 16, the period start below it. b at the cap is not
/// reported. The store reopens holding 16 … 32, and 15 is expired.
#[test]
fn prune_retained_applies_the_cap() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(32)).await;
        let mut store = committed(&ctx, &blocks, 32).await;
        store.hooks.retain_max = Some(16);
        let (store, kept) = store.prune_retained(0).await.unwrap();
        assert_eq!(
            kept,
            Retention {
                b: 17,
                capped: true
            }
        );
        assert_eq!(store.retained_from(), Some(16));
        assert_eq!(store.history.oldest(), 16);
        let (store, kept) = store.prune_retained(17).await.unwrap();
        assert_eq!(
            kept,
            Retention {
                b: 17,
                capped: false
            }
        );
        drop(store);
        let store = reopen(&ctx, "open").await;
        assert_eq!(store.retained_from(), Some(16));
        for h in 16..=32 {
            assert!(receipts_verify(&receipt(&store, h).await, h), "block {h}");
        }
        assert_eq!(store.receipt_inputs(15).await.unwrap().err(), Some(Expired));
    });
}
