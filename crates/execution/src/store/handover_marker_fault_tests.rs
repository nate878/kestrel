//! Y5 step 0 and Q1 under interrupted writes: a configuration partition with a key in one CW
//! copy only, as a stop between a write's two syncs leaves it, and removals and syncs that
//! fail part-way through `begin`.

use super::{handover_marker_tests::*, handover_tests::*, tests::*, *};
use crate::state::{self, PINNED, Staging, State};
use commonware_parallel::Sequential;
use commonware_runtime::{
    Runner as _, Supervisor as _,
    deterministic::{self, FaultConfig},
};
use commonware_storage::{
    metadata::{Config as MetadataConfig, Metadata},
    translator::EightCap,
};
use commonware_utils::{
    probability,
    sequence::{FixedBytes, U64},
};

/// The configuration partition's keys (Q1): the ID, and the staging marker.
const ID_KEY: U64 = U64::new(0);
const MARKER_KEY: U64 = U64::new(1);

/// Puts `id` under `key` and syncs once: the newer CW copy holds it, the older does not.
async fn put_in_one_copy(ctx: &Ctx, key: U64, id: [u8; 32]) {
    let cfg = MetadataConfig {
        partition: "node-state-config".into(),
        codec_config: (),
    };
    let mut store = Metadata::<Ctx, U64, FixedBytes<32>>::init(ctx.child("one_copy"), cfg)
        .await
        .unwrap();
    store.put(key, FixedBytes::new(id));
    drop(store.sync().await.unwrap());
}

/// A stop between the ID's two syncs, then a reopen: whichever copy is later damaged, the ID
/// stays visible, so no binary takes the store for an unfinished handover.
#[test]
fn reopened_store_survives_a_stop_between_id_syncs() {
    for copy in COPIES {
        run(|ctx| async move {
            let chain = chain(&ctx, "id_window", false).await;
            stopped(&ctx, &chain).await;
            put_in_one_copy(&ctx, ID_KEY, PINNED.id()).await;
            let l = layout("node");
            let opened = TestStore::open(ctx.child("open"), &l, &BTreeMap::new()).await;
            drop(opened.unwrap());
            damage(&ctx, "node-state-config", Some(&[copy])).await;
            let begun = begin(&ctx, &chain).await;
            assert!(
                matches!(
                    begun,
                    Err(Error::State(state::Error::ConfigIdExists { .. }))
                ),
                "{copy:?}: {:?}",
                begun.err()
            );
            let reopened = TestStore::open(ctx.child("reopen"), &l, &BTreeMap::new()).await;
            assert!(reopened.is_ok(), "{copy:?}: {:?}", reopened.err());
        });
    }
}

/// A marker in one copy, as a failed second sync leaves it: `begin`'s own read writes it to
/// both, so right after `begin`, with either copy damaged, the marker is still this binary's.
#[test]
fn retry_completes_a_marker_in_one_copy() {
    for copy in COPIES {
        run(|ctx| async move {
            let chain = chain(&ctx, "marker_window", false).await;
            put_in_one_copy(&ctx, MARKER_KEY, PINNED.id()).await;
            drop(begin(&ctx, &chain).await.unwrap());
            damage(&ctx, "node-state-config", Some(&[copy])).await;
            assert_eq!(staging(&ctx).await, Staging::Ours, "{copy:?}");
            let (store, _) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
            assert_handed_over(&ctx, store, &chain, X, B).await;
        });
    }
}

/// A creation stopped once its ID is in one copy opens: genesis was committed before the ID.
/// The open's read writes the ID to both copies, so either copy may then be damaged.
#[test]
fn create_stopped_between_id_syncs_opens() {
    for copy in COPIES {
        run(|ctx| async move {
            let chain = chain(&ctx, "create_window", false).await;
            let l = layout("node");
            drop(
                TestStore::create_executed(ctx.child("create"), &l, chain.blocks[0].clone()).await,
            );
            // The older copy without the ID, the newer with it.
            let cfg = MetadataConfig {
                partition: "node-state-config".into(),
                codec_config: (),
            };
            let mut store = Metadata::<Ctx, U64, FixedBytes<32>>::init(ctx.child("cfg"), cfg)
                .await
                .unwrap();
            store.remove(&ID_KEY);
            let store = store.sync().await.unwrap();
            drop(store);
            put_in_one_copy(&ctx, ID_KEY, PINNED.id()).await;
            let opened = TestStore::open(ctx.child("open"), &l, &BTreeMap::new()).await;
            drop(opened.unwrap());
            damage(&ctx, "node-state-config", Some(&[copy])).await;
            let (store, _) = TestStore::open(ctx.child("reopen"), &l, &BTreeMap::new())
                .await
                .unwrap();
            assert_eq!(store.published().tip().header, header(&chain.blocks[0]));
        });
    }
}

/// The marker a read finds, rewritten to both copies.
async fn staging(ctx: &Ctx) -> Staging {
    let l = layout("node");
    let staging = State::<Ctx, EightCap, Sequential>::staging(ctx.child("read"), &l);
    staging.await.unwrap()
}

fn seeded(seed: u64) -> deterministic::Runner {
    deterministic::Runner::new(deterministic::Config::default().with_seed(seed))
}

/// Removals that fail at random points of a stale-marker `begin`, with every leftover
/// partition seeded, over seeds: after each failure the marker is still the stale one and the
/// old data only shrink, and a failed last removal, the configuration partition's, leaves none
/// of them. A retry completes. Removing the marker's partition first fails this at once.
#[test]
fn stale_marker_outlives_every_leftover() {
    let (mut partial, mut last) = (false, false);
    for seed in 0..64 {
        if partial && last && seed >= 8 {
            break;
        }
        let (p, l) = seeded(seed).start(|ctx| async move {
            let chain = chain(&ctx, "removals", false).await;
            stopped(&ctx, &chain).await;
            seed_legacy(&ctx).await;
            set_marker(&ctx, Some(another_format())).await;
            let mut before = leftovers_held(&ctx).await;
            assert_eq!(before, LEFTOVERS.len());
            let (mut partial, mut last) = (false, false);
            for attempt in 0.. {
                assert!(
                    attempt < 200,
                    "seed {seed}: begin never got past the faults"
                );
                ctx.storage_fault_config().write().remove_rate = Some(probability!(0.1));
                let begun = begin(&ctx, &chain).await;
                *ctx.storage_fault_config().write() = FaultConfig::default();
                if let Ok(handover) = begun {
                    drop(handover);
                    break;
                }
                let held = leftovers_held(&ctx).await;
                assert!(held <= before, "seed {seed}: old data came back");
                before = held;
                assert_eq!(
                    staging(&ctx).await,
                    Staging::Stale,
                    "seed {seed}, attempt {attempt}: {held} partitions left"
                );
                partial |= held > 0 && held < LEFTOVERS.len();
                last |= held == 0;
            }
            let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
            assert_eq!(responses, responses_for(X, B), "seed {seed}");
            assert_handed_over(&ctx, store, &chain, X, B).await;
            (partial, last)
        });
        partial |= p;
        last |= l;
    }
    assert!(partial, "no seed failed between two removals");
    assert!(last, "no seed failed the configuration partition's removal");
}

/// Syncs that fail at random points of a stale-marker `begin` (the read's rewrite, the
/// marker's two syncs, the archive's floor): data on disk are never left without a marker, and
/// a retry completes.
#[test]
fn stale_marker_survives_failed_syncs() {
    for seed in 0..8 {
        seeded(seed).start(|ctx| async move {
            let chain = chain(&ctx, "syncs", false).await;
            stopped(&ctx, &chain).await;
            seed_legacy(&ctx).await;
            set_marker(&ctx, Some(another_format())).await;
            for attempt in 0.. {
                assert!(attempt < 64, "seed {seed}: begin never got past the faults");
                ctx.storage_fault_config().write().sync_rate = Some(probability!(0.1));
                let begun = begin(&ctx, &chain).await;
                *ctx.storage_fault_config().write() = FaultConfig::default();
                if let Ok(handover) = begun {
                    drop(handover);
                    break;
                }
                let held = leftovers_held(&ctx).await;
                assert!(
                    held == 0 || staging(&ctx).await != Staging::Missing,
                    "seed {seed}, attempt {attempt}: {held} partitions hold data with no marker"
                );
            }
            let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
            assert_eq!(responses, responses_for(X, B), "seed {seed}");
            assert_handed_over(&ctx, store, &chain, X, B).await;
        });
    }
}

/// How many of the leftover partitions hold a blob.
async fn leftovers_held(ctx: &Ctx) -> usize {
    let mut held = 0;
    for suffix in LEFTOVERS {
        if holds(ctx, suffix).await {
            held += 1;
        }
    }
    held
}
