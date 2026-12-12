//! R3, M3: retention pruning runs at most once per archive section, which bounds Commonware's
//! persisted MMR pins (one entry per prune, never removed: an upstream issue), and a prune
//! interrupted between the two stores, in either order, reopens and completes.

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
            store = store.prune_retained(tip).await.unwrap();
        }
        assert_eq!(store.archive.floor(), Some(TIP));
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
            let store = store.prune_retained(9).await.unwrap();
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
