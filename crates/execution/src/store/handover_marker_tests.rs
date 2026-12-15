//! Y5 step 0: the handover's staging marker. What an unfinished handover left is reused only
//! under the storage format that wrote it; under another, every partition a handover writes is
//! removed unread, so it is never opened. Data with no marker are refused, never removed.

use super::{
    archive::BlockArchive, disk::BoundaryStore, handover::Step, handover_tests::*, tests::*, *,
};
use crate::{
    history::History,
    state::{
        self, PINNED, State, SyncError,
        sync_fixtures::{TestState, honest},
    },
};
use commonware_parallel::Sequential;
use commonware_runtime::{
    Blob as _, Runner as _, Storage as _, Supervisor as _,
    deterministic::{self, FaultConfig},
};
use commonware_storage::{
    metadata::{Config as MetadataConfig, Metadata},
    translator::EightCap,
};
use commonware_utils::{probability, sequence::U64};

/// Every partition a handover writes besides the configuration partition, after the node's
/// prefix, as the spec lists them (Y5 step 0).
pub(super) const LEFTOVERS: [&str; 16] = [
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

/// CW `Metadata`'s two copies.
pub(super) const COPIES: [&[u8]; 2] = [b"left", b"right"];

/// Another storage format's ID: only the history journal's blob differs.
pub(super) fn another_format() -> [u8; 32] {
    let mut other = PINNED.clone();
    other.history_blob += 1;
    other.id()
}

/// Sets or clears the node directory's staging marker.
pub(super) async fn set_marker(ctx: &Ctx, id: Option<[u8; 32]>) {
    State::<Ctx, EightCap, Sequential>::set_staging(ctx.child("marker"), "node", id).await;
}

fn x(chain: &Chain) -> Header {
    header(&chain.blocks[X as usize])
}

pub(super) async fn begin(ctx: &Ctx, chain: &Chain) -> Result<TestHandover, Error> {
    Handover::begin(
        ctx.child("begin"),
        &layout("node"),
        x(chain),
        B,
        Kept::for_tests(4),
    )
    .await
}

/// A handover to X from b stopped once every store but the ID is written.
pub(super) async fn stopped(ctx: &Ctx, chain: &Chain) {
    let stopped = hand_over(ctx, chain, X, B, Some(Step::Boundary), "a").await;
    assert!(
        matches!(stopped, Err(Error::HandoverStopped(Step::Boundary))),
        "{:?}",
        stopped.err()
    );
}

/// Overwrites every byte of the named blobs of `partition`, or all of its blobs.
pub(super) async fn damage(ctx: &Ctx, partition: &str, names: Option<&[&[u8]]>) -> usize {
    let names = match names {
        Some(names) => names.iter().map(|n| n.to_vec()).collect(),
        None => ctx.scan(partition).await.unwrap_or_default(),
    };
    for name in &names {
        let (blob, len) = ctx.open(partition, name).await.unwrap();
        let garbage = vec![0xA5; len.max(64) as usize];
        blob.write_at(0, garbage, Default::default()).await.unwrap();
        blob.sync().await.unwrap();
    }
    names.len()
}

/// Overwrites every leftover blob, so any store that opened one would stop.
async fn fill_with_garbage(ctx: &Ctx) {
    let mut filled = 0;
    for suffix in LEFTOVERS {
        filled += damage(ctx, &format!("node-{suffix}"), None).await;
    }
    assert!(filled > 0, "the stopped handover left nothing");
}

/// Seeds both legacy partitions CW still reads, so every leftover partition holds a blob.
pub(super) async fn seed_legacy(ctx: &Ctx) {
    for legacy in ["node-state-log_offsets", "node-history-nodes"] {
        let (blob, _) = ctx.open(legacy, &0u64.to_be_bytes()).await.unwrap();
        blob.write_at(0, vec![1; 64], Default::default())
            .await
            .unwrap();
        blob.sync().await.unwrap();
    }
}

pub(super) async fn holds(ctx: &Ctx, suffix: &str) -> bool {
    !ctx.scan(&format!("node-{suffix}"))
        .await
        .unwrap_or_default()
        .is_empty()
}

#[test]
fn handover_discards_another_formats_leftovers() {
    // A complete run for this X and b under another format's marker: nothing is reused, so
    // every block is fetched again.
    run(|ctx| async move {
        let chain = chain(&ctx, "stale", false).await;
        stopped(&ctx, &chain).await;
        set_marker(&ctx, Some(another_format())).await;
        let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
        assert_eq!(responses, responses_for(X, B));
        assert_handed_over(&ctx, store, &chain, X, B).await;
    });
    // The control: each store that opened the garbage below would stop.
    run(|ctx| async move {
        let chain = chain(&ctx, "garbage", false).await;
        stopped(&ctx, &chain).await;
        fill_with_garbage(&ctx).await;
        assert!(
            BlockArchive::init(ctx.child("archive"), "node")
                .await
                .is_err()
        );
        assert!(
            History::init(ctx.child("history"), "node", Sequential)
                .await
                .is_err()
        );
        assert!(
            BoundaryStore::init(ctx.child("boundary"), "node")
                .await
                .is_err()
        );
        // The state's grafted-tree metadata, which QMDB opens first.
        let cfg = MetadataConfig {
            partition: "node-state-grafted".into(),
            codec_config: (),
        };
        let grafted = Metadata::<Ctx, U64, U64>::init(ctx.child("grafted"), cfg).await;
        assert!(grafted.is_err());
    });
    // The same garbage under another format's marker: never opened.
    run(|ctx| async move {
        let chain = chain(&ctx, "garbage", false).await;
        stopped(&ctx, &chain).await;
        fill_with_garbage(&ctx).await;
        set_marker(&ctx, Some(another_format())).await;
        let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
        assert_eq!(responses, responses_for(X, B));
        assert_handed_over(&ctx, store, &chain, X, B).await;
    });
}

/// After a stale-marker `begin`, storage is byte for byte what a fresh `begin` leaves beside
/// the same peers: every partition the stopped handover wrote, and both legacy partitions CW
/// still reads, are gone.
#[test]
fn handover_removes_every_leftover() {
    let stale = deterministic::Runner::default().start(|ctx| async move {
        let chain = chain(&ctx, "audit", false).await;
        stopped(&ctx, &chain).await;
        seed_legacy(&ctx).await;
        set_marker(&ctx, Some(another_format())).await;
        drop(begin(&ctx, &chain).await.unwrap());
        ctx.storage_audit()
    });
    let fresh = deterministic::Runner::default().start(|ctx| async move {
        let chain = chain(&ctx, "audit", false).await;
        // The peer's state the stopped handover synced from, as it left it.
        drop(peer_state(&ctx, &chain, X, "a").await);
        drop(begin(&ctx, &chain).await.unwrap());
        ctx.storage_audit()
    });
    assert_eq!(stale, fresh);

    // A removal that fails, or a marker write that fails, leaves a retry that removes
    // everything: the marker is written only after the last removal.
    for remove in [true, false] {
        run(|ctx| async move {
            let chain = chain(&ctx, "faulty", false).await;
            stopped(&ctx, &chain).await;
            set_marker(&ctx, Some(another_format())).await;
            {
                let faults = ctx.storage_fault_config();
                let mut faults = faults.write();
                if remove {
                    faults.remove_rate = Some(probability!(1.0));
                } else {
                    faults.sync_rate = Some(probability!(1.0));
                }
            }
            let failed = begin(&ctx, &chain).await;
            *ctx.storage_fault_config().write() = FaultConfig::default();
            assert!(failed.is_err(), "remove {remove}");
            let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
            assert_eq!(responses, responses_for(X, B), "remove {remove}");
            assert_handed_over(&ctx, store, &chain, X, B).await;
        });
    }
}

/// Data and no marker were never a handover's: `begin` refuses and removes nothing, whichever
/// partition holds them.
#[test]
fn handover_refuses_unmarked_data() {
    run(|ctx| async move {
        let chain = chain(&ctx, "unmarked", false).await;
        stopped(&ctx, &chain).await;
        set_marker(&ctx, None).await;
        let begun = begin(&ctx, &chain).await;
        assert!(matches!(begun, Err(Error::NotFresh)), "{:?}", begun.err());
        for suffix in ["state-merkle", "archive-values", "history-pins", "boundary"] {
            assert!(holds(&ctx, suffix).await, "{suffix} was removed");
        }
    });
    for suffix in LEFTOVERS {
        run(|ctx| async move {
            let chain = chain(&ctx, "one_blob", false).await;
            let partition = format!("node-{suffix}");
            let (blob, _) = ctx.open(&partition, b"leftover").await.unwrap();
            blob.write_at(0, vec![7; 64], Default::default())
                .await
                .unwrap();
            blob.sync().await.unwrap();
            drop(blob);
            let begun = begin(&ctx, &chain).await;
            assert!(
                matches!(begun, Err(Error::NotFresh)),
                "{suffix}: {:?}",
                begun.err()
            );
            assert_eq!(
                ctx.scan(&partition).await.unwrap(),
                vec![b"leftover".to_vec()]
            );
            let (blob, len) = ctx.open(&partition, b"leftover").await.unwrap();
            let bytes = blob
                .read_at(0, len as usize, Default::default())
                .await
                .unwrap();
            assert_eq!(bytes.coalesce().as_ref(), &[7; 64][..], "{suffix}");
        });
    }
}

/// D-5: the syncing start classifies its directory before it asks any peer. Data without a
/// marker (a complete store whose ID copies are both gone among them) are refused at once; an
/// empty directory, or one under this binary's marker, may begin.
#[test]
fn unmarked_data_refused_before_any_peer() {
    run(|ctx| async move {
        assert!(TestHandover::may_begin(&ctx, &layout("node")).await.is_ok());
        let chain = chain(&ctx, "unmarked", false).await;
        stopped(&ctx, &chain).await;
        assert!(TestHandover::may_begin(&ctx, &layout("node")).await.is_ok());
        set_marker(&ctx, None).await;
        let checked = TestHandover::may_begin(&ctx, &layout("node")).await;
        assert!(matches!(checked, Err(Error::NotFresh)), "{checked:?}");
    });
}

/// Every write to the configuration partition is in both CW copies: one damaged copy hides
/// neither the ID nor the marker, and both damaged is corruption, never a missing ID.
#[test]
fn config_partition_survives_one_damaged_copy() {
    let cases: [&[&[u8]]; 3] = [&COPIES[..1], &COPIES[1..], &COPIES];
    for copies in cases {
        let one = copies.len() == 1;
        // A handed-over store opens, and `begin` refuses it.
        run(|ctx| async move {
            let chain = chain(&ctx, "handed", false).await;
            drop(hand_over(&ctx, &chain, X, B, None, "a").await.unwrap());
            damage(&ctx, "node-state-config", Some(copies)).await;
            let opened = TestStore::open(ctx.child("open"), &layout("node")).await;
            let begun = begin(&ctx, &chain).await;
            if one {
                assert!(opened.is_ok(), "{copies:?}: {:?}", opened.err());
                assert!(matches!(
                    begun,
                    Err(Error::State(state::Error::ConfigIdExists { .. }))
                ));
            } else {
                // Both damaged: corruption, which stops the node, never a missing ID.
                assert!(
                    matches!(opened, Err(Error::Corrupt(_))),
                    "{:?}",
                    opened.err()
                );
                assert!(matches!(begun, Err(Error::Corrupt(_))), "{:?}", begun.err());
            }
            assert!(holds(&ctx, "archive-values").await);
        });
        // An unfinished handover's marker: the next attempt still reuses what it left.
        run(|ctx| async move {
            let chain = chain(&ctx, "marked", false).await;
            stopped(&ctx, &chain).await;
            damage(&ctx, "node-state-config", Some(copies)).await;
            if one {
                let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
                assert_eq!(responses, 0, "{copies:?}");
                assert_handed_over(&ctx, store, &chain, X, B).await;
            } else {
                let begun = begin(&ctx, &chain).await;
                assert!(matches!(begun, Err(Error::Corrupt(_))), "{:?}", begun.err());
                assert!(holds(&ctx, "archive-values").await);
            }
        });
        // A created store opens.
        run(|ctx| async move {
            let chain = chain(&ctx, "created", false).await;
            let l = layout("node");
            drop(
                TestStore::create_executed(ctx.child("create"), &l, chain.blocks[0].clone()).await,
            );
            damage(&ctx, "node-state-config", Some(copies)).await;
            let opened = TestStore::open(ctx.child("open"), &l).await;
            assert_eq!(opened.is_ok(), one, "{copies:?}: {:?}", opened.err());
        });
    }
}

/// Creation refuses any staging marker, and `State::sync` another binary's, before opening a
/// store.
#[test]
fn create_and_sync_refuse_a_staged_directory() {
    for marker in [PINNED.id(), another_format()] {
        run(|ctx| async move {
            let chain = chain(&ctx, "create", false).await;
            set_marker(&ctx, Some(marker)).await;
            let l = layout("node");
            let created =
                TestStore::create_executed(ctx.child("create"), &l, chain.blocks[0].clone()).await;
            assert!(
                matches!(created, Err(Error::State(state::Error::NotFresh))),
                "{:?}",
                created.err()
            );
            for suffix in ["state-merkle", "archive-floor", "history-pins", "boundary"] {
                assert!(!holds(&ctx, suffix).await, "{suffix} was opened");
            }
        });
    }
    run(|ctx| async move {
        let chain = chain(&ctx, "sync", false).await;
        set_marker(&ctx, Some(another_format())).await;
        let (peer, root) = honest(peer_state(&ctx, &chain, X, "a").await).await;
        let synced = TestState::sync(ctx.child("sync"), &layout("node"), &root, peer).await;
        assert!(matches!(
            synced,
            Err(SyncError::State(state::Error::StagingMismatch { .. }))
        ));
        assert!(!holds(&ctx, "state-merkle").await);
    });
}
