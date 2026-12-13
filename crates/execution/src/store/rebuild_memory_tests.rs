//! Decision 0034's addendum and open finding F6: the incremental peak heap a rebuild holds
//! while it executes blocks again from their ancestry (execution AP5), above what the store, the
//! chain and its ancestry already held. These are requested heap bytes (`heap`), not resident
//! memory. Every QMDB layer keeps a reference and a commitment for each unapplied ancestor, so
//! the heap grows with the square of the depth as well as with the blocks' contents: ordinary
//! test blocks show the first, blocks at about 97% of the WAL entry's cap the second.

use super::{block::MAX_CHANGES, testing::*, *};
use crate::{heap, state::VALUE_MAX};
use commonware_codec::EncodeSize as _;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};

/// Depths measured for this crate's ordinary test blocks, and for blocks near the cap.
const ORDINARY: [usize; 4] = [64, 256, 1_024, 2_048];
const FULL: [usize; 2] = [64, 128];

/// A block at the WAL entry's cap: `MAX_CHANGES` new keys, with values as long as keep the
/// entry within `MAX_ENTRY_BYTES`.
fn full(parent: usize, seed: u64) -> Spec {
    let per_change = (MAX_ENTRY_BYTES - (64 << 10)) / MAX_CHANGES;
    let len = (per_change - key(0).encode_size() - 3).min(VALUE_MAX);
    let changes = (0..MAX_CHANGES as u64)
        .map(|j| {
            (
                key(1_000_000 + seed * 10_000 + j),
                Some(vec![seed as u8; len]),
            )
        })
        .collect();
    Spec {
        parent,
        changes,
        receipts: block_receipts(seed),
        header_len: HEADER_PREFIX,
    }
}

/// The heap a store at genesis holds at most while it certifies the block `depth` + 1 high
/// from ancestry alone, so `depth` blocks are executed again first.
fn rebuild_peak(depth: usize, full_blocks: bool) -> isize {
    deterministic::Runner::default().start(|ctx| async move {
        let specs = (0..=depth + 1)
            .map(|i| match (i, full_blocks) {
                (0, _) | (_, false) => Spec::seeded(i.saturating_sub(1), i as u64),
                (_, true) => full(i - 1, i as u64),
            })
            .collect();
        let blocks = build_custom(&ctx, "ref", specs).await;
        if full_blocks {
            // Between 95% of the WAL entry's cap and the cap.
            let sizes = blocks[1..].iter().map(Block::entry_bytes);
            assert!(
                sizes
                    .into_iter()
                    .all(|b| b * 20 >= MAX_ENTRY_BYTES * 19 && b <= MAX_ENTRY_BYTES)
            );
        }
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        let last = blocks[depth + 1].clone();
        let ancestry = blocks[1..=depth].to_vec();
        let (_, base) = heap::take_peak();
        let (store, verdict) = store.certify(last, ancestry).await.unwrap();
        let (peak, _) = heap::take_peak();
        verdict.unwrap();
        drop(store);
        peak - base
    })
}

/// Prints each depth's peak, and the fitted term: per block for full blocks, per depth squared
/// for ordinary ones.
fn measure(kind: &str, depths: &[usize], full_blocks: bool) {
    if !heap::alone() {
        // The heap counts are the whole process's: other tests running beside this one would
        // be counted too. CI runs nextest, which gives every test its own process.
        eprintln!("skipped: run under nextest, one test per process");
        return;
    }
    heap::enable();
    for &depth in depths {
        let peak = rebuild_peak(depth, full_blocks);
        let d = depth as isize;
        eprintln!(
            "rebuild, {kind} blocks, depth {depth}: {peak} B; {} B per block, {} B per depth squared",
            peak / d,
            peak / (d * d)
        );
    }
}

#[test]
fn rebuild_memory() {
    measure("ordinary", &ORDINARY, false);
}

/// About 1 GB per 64 blocks of requested heap.
#[test]
#[ignore = "measurement: several GB of heap"]
fn rebuild_memory_full_blocks() {
    measure("full", &FULL, true);
}
