//! Y5 step 0 and Q1 under interrupted writes: a configuration partition with a key in one CW
//! copy only, as a stop between a write's two syncs leaves it, and removals and syncs that
//! fail part-way through `begin`.

use super::{handover::Step, handover_marker_tests::*, handover_tests::*, tests::*, *};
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

/// A marker in one copy, as a failed second sync leaves it: the retry writes it to both before
/// any data, so a later damaged copy still shows this binary's unfinished handover.
#[test]
fn retry_completes_a_marker_in_one_copy() {
    for copy in COPIES {
        run(|ctx| async move {
            let chain = chain(&ctx, "marker_window", false).await;
            put_in_one_copy(&ctx, MARKER_KEY, PINNED.id()).await;
            let stop = hand_over(&ctx, &chain, X, B, Some(Step::Boundary), "a").await;
            assert!(matches!(stop, Err(Error::HandoverStopped(Step::Boundary))));
            damage(&ctx, "node-state-config", Some(&[copy])).await;
            let resumed = hand_over(&ctx, &chain, X, B, None, "b").await;
            assert!(resumed.is_ok(), "{copy:?}: {:?}", resumed.as_ref().err());
            let (store, responses) = resumed.unwrap();
            assert_eq!(responses, 0, "{copy:?}");
            assert_handed_over(&ctx, store, &chain, X, B).await;
        });
    }
}

/// Removals and syncs that fail at random points of a stale-marker `begin`, over seeds: after
/// every failure, data still on disk are under the stale marker or this binary's, never under
/// none, and a retry ends with a complete handover. Removing the marker's partition before the
/// data, or writing data before the marker, leaves data with no marker.
#[test]
fn stale_marker_outlives_every_leftover() {
    let mut partial = 0;
    for seed in 0..8 {
        let cfg = deterministic::Config::default().with_seed(seed);
        partial += deterministic::Runner::new(cfg).start(|ctx| async move {
            let chain = chain(&ctx, "faults", false).await;
            stopped(&ctx, &chain).await;
            set_marker(&ctx, Some(another_format())).await;
            let mut partial = 0;
            for attempt in 0.. {
                assert!(attempt < 64, "seed {seed}: begin never got past the faults");
                {
                    let faults = ctx.storage_fault_config();
                    let mut faults = faults.write();
                    faults.remove_rate = Some(probability!(0.1));
                    faults.sync_rate = Some(probability!(0.1));
                }
                let begun = begin(&ctx, &chain).await;
                *ctx.storage_fault_config().write() = FaultConfig::default();
                if let Ok(handover) = begun {
                    drop(handover);
                    break;
                }
                let held = leftovers_held(&ctx).await;
                if held > 0 && held < LEFTOVERS.len() {
                    partial += 1;
                }
                let l = layout("node");
                let staging = State::<Ctx, EightCap, Sequential>::staging(ctx.child("read"), &l);
                let staging = staging.await.unwrap();
                assert!(
                    held == 0 || staging != Staging::Missing,
                    "seed {seed}, attempt {attempt}: {held} partitions hold data with no marker"
                );
            }
            let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
            assert_eq!(responses, responses_for(X, B), "seed {seed}");
            assert_handed_over(&ctx, store, &chain, X, B).await;
            partial
        });
    }
    assert!(partial > 0, "no seed failed between two removals");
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
