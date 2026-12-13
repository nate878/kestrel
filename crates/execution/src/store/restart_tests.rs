//! G4 after Codex round 1: stores ahead of the boundary, WAL lineage, finalizations from
//! consensus, pruning resumed on open, torn writes inside syncs, malformed WAL frames.

use super::{archive_tests::assert_archive, tests::*, *};
use crate::history::History;
use commonware_codec::RangeCfg;
use commonware_parallel::Sequential;
use commonware_runtime::{
    Blob as _, ReadOptions, Runner as _, Storage as _, Supervisor as _,
    buffer::paged::CacheRef,
    deterministic::{self, FaultConfig, PartialWriteMode, WriteConfig},
};
use commonware_storage::journal::segmented::variable::{Config as JournalConfig, Journal};
use commonware_utils::{NZU16, NZUsize, probability};

async fn open(
    ctx: &Ctx,
    label: &'static str,
    finalized: &[(u64, Digest)],
) -> Result<(TestStore, BTreeMap<u64, Digest>), Error> {
    let finalized = finalized.iter().copied().collect();
    TestStore::open(ctx.child(label), &layout("node"), &finalized).await
}

async fn committed(ctx: &Ctx, blocks: &[Block], to: usize) -> TestStore {
    let store = TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
        .await
        .unwrap();
    extend(store, &blocks[1..=to]).await
}

/// A complete history leaf past the boundary, which no G2 step writes, is corruption: it is
/// not truncated away.
#[test]
fn restart_halts_on_history_ahead_of_boundary() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(3)).await;
        drop(committed(&ctx, &blocks, 2).await);
        let history = History::init(ctx.child("extra"), "node", Sequential)
            .await
            .unwrap();
        let batch = history.stage(None, &digest(&blocks[3]));
        drop(history.apply(&batch).await.unwrap());
        assert!(matches!(
            open(&ctx, "open", &[]).await,
            Err(Error::Corrupt(_))
        ));
    });
}

/// A certified block above the boundary whose parent is in neither the WAL nor the committed
/// chain is corruption, not a stale fork.
#[test]
fn restart_halts_on_missing_wal_parent() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(4)).await;
        let store = committed(&ctx, &blocks, 2).await;
        drop(certify_all(store, &blocks[3..5]).await);
        ctx.remove("node-wal", Some(&3u64.to_be_bytes()))
            .await
            .unwrap();
        assert!(matches!(
            open(&ctx, "open", &[]).await,
            Err(Error::Corrupt(_))
        ));
    });
}

/// A stale fork's descendants are dropped on restart; a finalization that conflicts with the
/// committed chain is corruption; one the WAL does not hold is returned to the caller.
#[test]
fn restart_sorts_stale_forks_and_finalizations() {
    run(|ctx| async move {
        // genesis ← 1 ← 2 ← 3a ← 4a, 2 ← 3b.
        let specs = [(0, 0), (0, 1), (1, 2), (2, 3), (3, 4), (2, 1_003)];
        let blocks = build(&ctx, "ref", &specs).await;
        let store = committed(&ctx, &blocks, 2).await;
        let store = certify_all(store, &blocks[3..6]).await;
        let store = finalize(store, &blocks[5]).await;
        assert_eq!(store.published().tip().header, header(&blocks[5]));
        drop(store);

        let (store, unresolved) = open(&ctx, "a", &[]).await.unwrap();
        assert_eq!(store.published().tip().header, header(&blocks[5]));
        assert!(store.pending_blocks().is_empty());
        assert!(unresolved.is_empty());
        drop(store);

        let unknown = (7, Digest::from([9; 32]));
        let (store, unresolved) = open(&ctx, "b", &[unknown]).await.unwrap();
        assert_eq!(unresolved, BTreeMap::from([unknown]));
        drop(store);

        // 3a conflicts with the committed 3b; 4a descends from it.
        for (label, conflict) in [
            ("c", (3, digest(&blocks[3]))),
            ("d", (4, digest(&blocks[4]))),
        ] {
            assert!(
                matches!(open(&ctx, label, &[conflict]).await, Err(Error::Corrupt(_))),
                "{conflict:?}"
            );
        }
    });
}

/// A crash after publication and before the WAL is pruned: `open` resumes the pruning.
#[test]
fn restart_before_pruning_resumes_it() {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(5)).await;
        let store = committed(&ctx, &blocks, 4).await;
        let mut store = certify(store, &blocks[5]).await;
        store.hooks.stop = Some(Point::AfterPublish);
        assert!(store.finalize(digest(&blocks[5])).await.is_err());
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let (store, _) = open(&ctx, "open", &[]).await.unwrap();
        assert_eq!(tip_height(&store), 5);
        assert_eq!(store.wal.oldest(), Some(4));
    });
}

/// Points where the next sync fails and the crash keeps a random prefix of its unsynced
/// writes: the WAL append, the boundary record, the MMR append, the QMDB commit and the archive
/// write.
const TORN: [Point; 5] = [
    Point::BeforeWal,
    Point::BeforeBoundary,
    Point::AfterBoundary,
    Point::AfterHistory,
    Point::AfterState,
];

/// Block 3 tears inside the first archive section; block 4 is the first write into a new one.
#[test]
fn torn_writes_inside_syncs_restart() {
    for (point, target) in TORN.into_iter().flat_map(|p| [(p, 3usize), (p, 4)]) {
        let (_, checkpoint) =
            deterministic::Runner::default().start_and_recover(move |ctx| async move {
                let blocks = build(&ctx, "ref", &linear(7)).await;
                let mut store = committed(&ctx, &blocks, target - 1).await;
                let faults = ctx.storage_fault_config();
                store.hooks.fault = Some((
                    point,
                    Box::new(move || {
                        let mut f = faults.write();
                        f.sync_rate = Some(probability!(1.0));
                        f.write_rate = Some(WriteConfig {
                            failure_rate: probability!(0.0),
                            retention_rate: probability!(0.5),
                            mode: PartialWriteMode::Prefix,
                        });
                    }),
                ));
                let failed = match store.certify(blocks[target].clone()).await {
                    Err(e) => e,
                    Ok((store, _)) => match store.finalize(digest(&blocks[target])).await {
                        Err(e) => e,
                        Ok(_) => unreachable!("{point:?}: no sync failed"),
                    },
                };
                assert!(!matches!(failed, Error::Corrupt(_)), "{point:?}: {failed}");
            });
        deterministic::Runner::from(checkpoint).start(move |ctx| async move {
            *ctx.storage_fault_config().write() = FaultConfig::default();
            let blocks = build(&ctx, "ref2", &linear(7)).await;
            let t = target as u64;
            let (store, unresolved) = open(&ctx, "open", &[(t, digest(&blocks[target]))])
                .await
                .unwrap();
            let store = if unresolved.is_empty() {
                store
            } else {
                deliver(store, &blocks[target]).await
            };
            assert_eq!(tip_height(&store), t, "{point:?} at {target}");
            assert_archive(&store, &blocks, t).await;
            let store = extend(store, &blocks[target + 1..target + 3]).await;
            assert_eq!(store.published().tip().header, header(&blocks[target + 2]));
            assert_archive(&store, &blocks, t + 2).await;
        });
    }
}

/// Refused blocks leave nothing durable: after a crash, the WAL replays only the good one.
#[test]
fn rejected_blocks_leave_nothing_durable() {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let mut store = committed(&ctx, &blocks, 1).await;
        for at in [121, 153, 185, 57] {
            let mut bad = blocks[2].clone();
            bad.header[at] ^= 1;
            let (s, verdict) = store.certify(bad).await.unwrap();
            assert!(verdict.is_err());
            store = s;
        }
        drop(certify(store, &blocks[2]).await);
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let blocks = build(&ctx, "ref2", &linear(2)).await;
        let (store, _) = open(&ctx, "open", &[]).await.unwrap();
        assert_eq!(store.pending_blocks(), vec![(2, digest(&blocks[2]))]);
    });
}

/// A complete WAL frame that does not decode under the WAL's bounds is corruption, not a
/// storage error.
#[test]
fn malformed_wal_frame_is_corrupt() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        drop(committed(&ctx, &blocks, 2).await);
        // The WAL's own entry type, read with a looser header bound.
        let mut codec = super::block::entry_cfg();
        codec.1 = (RangeCfg::new(0..=HEADER_MAX), ());
        let cfg = JournalConfig {
            partition: "node-wal".into(),
            compression: None,
            codec_config: codec,
            page_cache: CacheRef::new(NZU16!(4_096), NZUsize!(16)),
            write_buffer: NZUsize!(1 << 16),
            replay_buffer: NZUsize!(1 << 16),
        };
        let mut recovery =
            Journal::<_, super::block::Entry>::init(ctx.child("raw"), cfg, ReadOptions::default())
                .await
                .unwrap();
        while let Some(item) = recovery.next().await {
            item.unwrap();
        }
        let journal = recovery.finish().unwrap();
        let entry = (0u8, vec![1u8; 10], Default::default(), Vec::new());
        let (journal, _, _) = journal.append(3, &entry).await.unwrap();
        drop(journal.sync(3).await.unwrap());
        assert!(matches!(
            open(&ctx, "open", &[]).await,
            Err(Error::Corrupt(_))
        ));
    });
}

/// A boundary record with both CW `Metadata` copies damaged is corruption: the node halts and
/// does not open as if it had no record.
#[test]
fn boundary_record_with_both_copies_damaged_halts() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        drop(committed(&ctx, &blocks, 2).await);
        for name in [b"left".as_slice(), b"right"] {
            let (blob, len) = ctx.open("node-boundary", name).await.unwrap();
            assert!(len > 4);
            let byte = blob
                .read_at(len - 1, 1, ReadOptions::default())
                .await
                .unwrap();
            let flipped = byte.coalesce().as_ref()[0] ^ 0xff;
            blob.write_at(len - 1, vec![flipped], Default::default())
                .await
                .unwrap();
            blob.sync().await.unwrap();
        }
        assert!(matches!(
            open(&ctx, "open", &[]).await,
            Err(Error::Corrupt(_))
        ));
    });
}

/// G4's replay bound: `open` reads exactly `MAX_REPLAY_BLOCKS` WAL blocks from the boundary's
/// parent up (99), and one more is corruption.
#[test]
fn restart_reads_up_to_the_replay_bound() {
    let bound = super::disk::MAX_REPLAY_BLOCKS;
    assert_eq!(bound, 99);
    for extra in [0, 1] {
        run(|ctx| async move {
            let blocks = build(&ctx, "ref", &linear(bound as u64 + 1)).await;
            // Committed at 2: the WAL keeps heights 1 and 2, then holds the chain above.
            let mut store = committed(&ctx, &blocks, 2).await;
            let above = bound - 2 + extra;
            for b in &blocks[3..3 + above] {
                store.wal = store.wal.append(header(b).height, b.clone()).await.unwrap();
            }
            drop(store);
            match open(&ctx, "open", &[]).await {
                Ok((store, _)) if extra == 0 => {
                    assert_eq!(store.pending_blocks().len(), above);
                    assert_eq!(tip_height(&store), 2);
                }
                Err(Error::Corrupt(_)) if extra == 1 => {}
                Ok(_) => unreachable!("{} blocks opened", bound + extra),
                Err(e) => unreachable!("{} blocks: {e}", bound + extra),
            }
        });
    }
}
