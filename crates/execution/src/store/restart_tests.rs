//! G4: stores ahead of the boundary, the uncommitted block above it, nothing taken from
//! consensus, pruning resumed on open, torn writes inside syncs, malformed WAL frames.

use super::{archive_tests::assert_archive, disk::Wal, tests::*, *};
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

async fn open(ctx: &Ctx, label: &'static str) -> Result<TestStore, Error> {
    TestStore::open(ctx.child(label), &layout("node")).await
}

/// The WAL entries at `section`, read whole from the journal.
async fn entries_at(ctx: &Ctx, label: &'static str, section: u64) -> usize {
    let cfg = JournalConfig {
        partition: "node-wal".into(),
        compression: None,
        codec_config: super::block::entry_cfg(),
        page_cache: CacheRef::new(NZU16!(4_096), NZUsize!(16)),
        write_buffer: NZUsize!(1 << 16),
        replay_buffer: NZUsize!(1 << 16),
    };
    let mut recovery =
        Journal::<_, super::block::Entry>::init(ctx.child(label), cfg, ReadOptions::default())
            .await
            .unwrap();
    let mut n = 0;
    while let Some(item) = recovery.next().await {
        n += usize::from(item.unwrap().0 == section);
    }
    drop(recovery.finish().unwrap());
    n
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
        assert!(matches!(open(&ctx, "open").await, Err(Error::Corrupt(_))));
    });
}

/// A crash after block 3's WAL entry and before its boundary record: `open` removes the entry,
/// a second start finds nothing to remove, and marshal's delivery writes it once (G4 step 5).
#[test]
fn restart_removes_an_uncommitted_entry() {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(3)).await;
        let mut store = committed(&ctx, &blocks, 2).await;
        store.hooks.stop = Some(Point::AfterWal);
        assert!(store.deliver_executed(blocks[3].clone()).await.is_err());
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let blocks = build(&ctx, "ref2", &linear(3)).await;
        assert_eq!(entries_at(&ctx, "before", 3).await, 1);
        let store = open(&ctx, "open").await.unwrap();
        assert_eq!(tip_height(&store), 2);
        assert_eq!(store.wal.newest(), Some(2));
        drop(store);
        let store = open(&ctx, "again").await.unwrap();
        let store = deliver(store, &blocks[3]).await;
        drop(store);
        assert_eq!(entries_at(&ctx, "after", 3).await, 1);
        assert_eq!(tip_height(&open(&ctx, "last").await.unwrap()), 3);
    });
}

/// The WAL entry above the boundary must extend the committed block, and none may sit higher:
/// no G2 step writes one (G4 step 5).
#[test]
fn restart_halts_on_wal_entry_past_h_plus_one() {
    // genesis ← 1 ← 2 ← 3 ← 4, 1 ← 2b ← 3b.
    let specs = [
        (0, 0),
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 4),
        (1, 1_002),
        (5, 1_003),
    ];
    for (label, at) in [("past", 4), ("foreign", 6)] {
        run(|ctx| async move {
            let blocks = build(&ctx, "ref", &specs).await;
            drop(committed(&ctx, &blocks, 2).await);
            let (wal, _) = Wal::init(ctx.child("wal"), "node", u64::MAX).await.unwrap();
            let height = header(&blocks[at]).height;
            drop(
                wal.append_raw(height, 0, blocks[at].clone(), Vec::new())
                    .await
                    .unwrap(),
            );
            assert!(
                matches!(open(&ctx, "open").await, Err(Error::Corrupt(_))),
                "{label}"
            );
        });
    }
}

/// Restart takes nothing from consensus and replays no speculative block: certified blocks are
/// gone, and marshal's deliveries resume the chain. A block on a branch the committed chain
/// left is then a foreign branch (G4 step 6, G1).
#[test]
fn restart_takes_nothing_from_consensus() {
    run(|ctx| async move {
        // genesis ← 1 ← 2 ← 3a ← 4a, 2 ← 3b.
        let specs = [(0, 0), (0, 1), (1, 2), (2, 3), (3, 4), (2, 1_003)];
        let blocks = build(&ctx, "ref", &specs).await;
        let store = committed(&ctx, &blocks, 2).await;
        drop(certify_all(store, &blocks[3..6]).await);

        let store = open(&ctx, "open").await.unwrap();
        assert_eq!(tip_height(&store), 2);
        assert!(store.pending_blocks().is_empty());
        assert_eq!(store.wal.newest(), Some(2));
        let store = deliver(store, &blocks[5]).await;
        let (_, verdict) = store
            .certify_executed(blocks[4].clone(), vec![blocks[3].clone()])
            .await
            .unwrap();
        assert!(matches!(verdict, Err(Reject::ForeignBranch)));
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
        assert!(store.deliver_executed(blocks[5].clone()).await.is_err());
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let store = open(&ctx, "open").await.unwrap();
        assert_eq!(tip_height(&store), 5);
        assert_eq!(store.wal.oldest(), Some(4));
    });
}

/// Points where the next sync fails and the crash keeps a random prefix of its unsynced
/// writes: the WAL append, the boundary record, the MMR append, the QMDB commit and the archive
/// write.
const TORN: [Point; 5] = [
    Point::BeforeWal,
    Point::AfterWal,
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
                let failed = match store
                    .certify_executed(blocks[target].clone(), Vec::new())
                    .await
                {
                    Err(e) => e,
                    Ok((store, _)) => match store.deliver_executed(blocks[target].clone()).await {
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
            let store = open(&ctx, "open").await.unwrap();
            // Torn before its boundary record, the block is delivered again (G5).
            let store = if tip_height(&store) == t {
                store
            } else {
                assert_eq!(tip_height(&store), t - 1, "{point:?} at {target}");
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

/// Refused and certified blocks leave nothing durable: after a crash, neither is held.
#[test]
fn rejected_blocks_leave_nothing_durable() {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let mut store = committed(&ctx, &blocks, 1).await;
        for at in [121, 153, 185, 57] {
            let mut bad = blocks[2].clone();
            bad.header[at] ^= 1;
            let (s, verdict) = store.certify_executed(bad, Vec::new()).await.unwrap();
            assert!(verdict.is_err());
            store = s;
        }
        drop(certify(store, &blocks[2]).await);
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let store = open(&ctx, "open").await.unwrap();
        assert!(store.pending_blocks().is_empty());
        assert_eq!(tip_height(&store), 1);
        assert_eq!(store.wal.newest(), Some(1));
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
        let entry = (
            0u8,
            vec![1u8; 10],
            Default::default(),
            Vec::new(),
            Vec::new(),
        );
        let (journal, _, _) = journal.append(3, &entry).await.unwrap();
        drop(journal.sync(3).await.unwrap());
        assert!(matches!(open(&ctx, "open").await, Err(Error::Corrupt(_))));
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
        assert!(matches!(open(&ctx, "open").await, Err(Error::Corrupt(_))));
    });
}

/// G4's replay bound: `open` reads at most `MAX_REPLAY_BLOCKS` WAL entries, counted over the
/// whole log: h − 1, h and an uncommitted h + 1 open; a fourth is corruption, whether it is a
/// second h + 1 or an h + 1 beside an older entry a stop kept from being pruned.
#[test]
fn restart_reads_up_to_the_replay_bound() {
    assert_eq!(super::disk::MAX_REPLAY_BLOCKS, 3);
    for case in ["next", "two next", "old and next"] {
        run(move |ctx| async move {
            let blocks = build(&ctx, "ref", &linear(4)).await;
            // Committed at 2: the WAL keeps heights 1 and 2.
            let mut store = committed(&ctx, &blocks, 2).await;
            let h = if case == "old and next" {
                // Block 3 committed with its WAL prune not run: the WAL holds 1, 2 and 3.
                store.hooks.stop = Some(Point::AfterPublish);
                let stopped = store.deliver_executed(blocks[3].clone()).await;
                assert!(matches!(stopped, Err(Error::Stopped(Point::AfterPublish))));
                3
            } else {
                drop(store);
                2
            };
            let (mut wal, _) = Wal::init(ctx.child("wal"), "node", u64::MAX).await.unwrap();
            let copies = if case == "two next" { 2 } else { 1 };
            for _ in 0..copies {
                wal = wal
                    .append(h + 1, blocks[h as usize + 1].clone())
                    .await
                    .unwrap();
            }
            drop(wal);
            match open(&ctx, "open").await {
                Ok(store) if case == "next" => {
                    assert_eq!(tip_height(&store), 2);
                    assert_eq!(store.wal.newest(), Some(2));
                }
                Err(Error::Corrupt(_)) if case != "next" => {}
                Ok(_) => unreachable!("{case} opened"),
                Err(e) => unreachable!("{case}: {e}"),
            }
        });
    }
}

/// Two WAL entries at one height are corruption, within the replay bound: at the boundary h,
/// and at h + 1 (G4).
#[test]
fn restart_halts_on_two_entries_at_one_height() {
    for (h, at) in [(2, 2), (0, 1)] {
        run(move |ctx| async move {
            let blocks = build(&ctx, "ref", &linear(3)).await;
            let mut store = committed(&ctx, &blocks, h).await;
            let copies = if at == h { 1 } else { 2 };
            for _ in 0..copies {
                store.wal = store
                    .wal
                    .append(at as u64, blocks[at].clone())
                    .await
                    .unwrap();
            }
            drop(store);
            assert!(
                matches!(open(&ctx, "open").await, Err(Error::Corrupt(_))),
                "{at}"
            );
        });
    }
}

/// G4 step 5 interrupted: the removal of the uncommitted entry at h + 1 fails. The next open
/// removes it, the block is delivered again, and its height holds one entry. (The removal's directory sync is the runtime's;
/// the deterministic runtime injects no fault there.)
#[test]
fn interrupted_removal_reopens() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(3)).await;
        let mut store = committed(&ctx, &blocks, 2).await;
        store.wal = store.wal.append(3, blocks[3].clone()).await.unwrap();
        drop(store);
        let (wal, _) = Wal::init(ctx.child("wal"), "node", 2).await.unwrap();
        ctx.storage_fault_config().write().remove_rate = Some(probability!(1.0));
        assert!(
            wal.remove_above(ctx.child("rewind"), "node", 2)
                .await
                .is_err()
        );
        *ctx.storage_fault_config().write() = FaultConfig::default();
        let store = open(&ctx, "open").await.unwrap();
        assert_eq!(store.wal.newest(), Some(2));
        let store = deliver(store, &blocks[3]).await;
        assert_eq!(tip_height(&store), 3);
        drop(store);
        assert_eq!(entries_at(&ctx, "count", 3).await, 1);
    });
}

/// A complete WAL frame at h − 1 whose header is malformed, or names another height, halts
/// restart even when the state is already at h and nothing is re-applied (G4).
#[test]
fn restart_halts_on_malformed_wal_parent() {
    for case in ["version", "height"] {
        run(move |ctx| async move {
            let blocks = build(&ctx, "ref", &linear(3)).await;
            drop(committed(&ctx, &blocks, 2).await);
            let parent = match case {
                "version" => {
                    let mut parent = blocks[1].clone();
                    parent.header[0] = 2;
                    parent
                }
                _ => blocks[3].clone(),
            };
            Wal::remove(&ctx, "node").await.unwrap();
            let (wal, _) = Wal::init(ctx.child("wal"), "node", u64::MAX).await.unwrap();
            let wal = wal.append_raw(1, 0, parent, Vec::new()).await.unwrap();
            drop(wal.append(2, blocks[2].clone()).await.unwrap());
            assert!(
                matches!(open(&ctx, "open").await, Err(Error::Corrupt(_))),
                "{case}"
            );
        });
    }
}

/// A checksummed WAL frame at h whose receipts are not its header's halts restart before the
/// archive's missing entry is rewritten from it (G4 step 3).
#[test]
fn restart_checks_wal_receipts_before_the_archive() {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let mut store = committed(&ctx, &blocks, 1).await;
        store.hooks.stop = Some(Point::AfterState);
        assert!(store.deliver_executed(blocks[2].clone()).await.is_err());
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let blocks = build(&ctx, "ref2", &linear(2)).await;
        let mut altered = blocks[2].clone();
        altered
            .receipts
            .push(core::array::from_fn(|k| u8::from(k == 0)));
        Wal::remove(&ctx, "node").await.unwrap();
        let (wal, _) = Wal::init(ctx.child("wal"), "node", u64::MAX).await.unwrap();
        let wal = wal.append(1, blocks[1].clone()).await.unwrap();
        drop(wal.append(2, altered).await.unwrap());
        assert!(matches!(open(&ctx, "open").await, Err(Error::Corrupt(_))));
    });
}
