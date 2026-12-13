//! Decision 0034's addendum: the heap a rebuild holds while it executes blocks again from
//! their ancestry (execution AP5), for this crate's ordinary test blocks and for blocks at the
//! WAL entry's cap. Each kind is measured at two depths, so a cost that grows faster than the
//! depth (a layer copying its parent's) shows. These are requested heap bytes (`heap`), not
//! resident memory, above what the store, the chain and its ancestry already held.

use super::{block::MAX_CHANGES, testing::*, *};
use crate::{heap, state::VALUE_MAX};
use commonware_codec::EncodeSize as _;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};

const DEPTHS: [usize; 2] = [16, 32];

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
        assert!(blocks.iter().all(|b| b.entry_bytes() <= MAX_ENTRY_BYTES));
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

#[test]
fn rebuild_memory_grows_with_depth() {
    if !heap::alone() {
        // The heap counts are the whole process's: other tests running beside this one would
        // be counted too. CI runs nextest, which gives every test its own process.
        eprintln!("skipped: run under nextest, one test per process");
        return;
    }
    heap::enable();
    for (kind, full_blocks) in [("ordinary", false), ("full", true)] {
        let [small, large] = DEPTHS.map(|depth| rebuild_peak(depth, full_blocks));
        let per_block = (large - small) / (DEPTHS[1] - DEPTHS[0]) as isize;
        eprintln!(
            "rebuild, {kind} blocks: {small} B at depth {}, {large} B at depth {}, {per_block} B per block",
            DEPTHS[0], DEPTHS[1]
        );
        // Linear in the depth: twice the blocks take less than 2.5 times the heap.
        assert!(large * 2 < small * 5, "{kind}: {small} B, then {large} B");
    }
}
