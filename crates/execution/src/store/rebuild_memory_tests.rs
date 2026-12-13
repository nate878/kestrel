//! Decision 0034's addendum, open finding F6 and decision 0037: the incremental peak heap a
//! rebuild holds while it executes blocks again from their ancestry (execution AP5), above what
//! the store, the chain and its ancestry already held, and the heap the cache then keeps for the
//! certified path. These are requested heap bytes (`heap`), not resident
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
/// Depths measured for empty blocks, as decision 0037's proposer rule makes past K.
const EMPTY: [usize; 3] = [1_024, 2_048, 4_096];
/// K blocks near the cap under 1,024 empty ones: the content and the empty term add up.
const MIXED: [(usize, usize); 1] = [(64, 1_024)];

/// What the blocks above genesis carry.
#[derive(Clone, Copy)]
enum Blocks {
    Ordinary,
    Full,
    Empty,
    /// This many near the cap, then empty ones.
    FullThenEmpty(usize),
}

fn empty(parent: usize) -> Spec {
    Spec {
        parent,
        changes: Default::default(),
        receipts: Vec::new(),
        header_len: HEADER_PREFIX,
    }
}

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
/// from ancestry alone, so `depth` blocks are executed again first, and the heap it still holds
/// afterwards: the certified path's `depth` + 1 layers, which the cache keeps (decision 0037).
fn rebuild_peak(depth: usize, kind: Blocks) -> (isize, isize) {
    deterministic::Runner::default().start(|ctx| async move {
        let specs = (0..=depth + 1)
            .map(|i| match (i, kind) {
                (0, _) | (_, Blocks::Ordinary) => Spec::seeded(i.saturating_sub(1), i as u64),
                (_, Blocks::Full) => full(i - 1, i as u64),
                (_, Blocks::FullThenEmpty(k)) if i <= k => full(i - 1, i as u64),
                (_, Blocks::Empty | Blocks::FullThenEmpty(_)) => empty(i - 1),
            })
            .collect();
        let blocks = build_custom(&ctx, "ref", specs).await;
        let full_count = match kind {
            Blocks::Full => depth + 1,
            Blocks::FullThenEmpty(k) => k,
            Blocks::Ordinary | Blocks::Empty => 0,
        };
        // Between 95% of the WAL entry's cap and the cap.
        let sizes = blocks[1..=full_count].iter().map(Block::entry_bytes);
        assert!(
            sizes
                .into_iter()
                .all(|b| b * 20 >= MAX_ENTRY_BYTES * 19 && b <= MAX_ENTRY_BYTES)
        );
        let store =
            TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
                .await
                .unwrap();
        // Held is counted from before the inputs are cloned, since `certify` frees them; the
        // peak from after, as the incremental cost of the call.
        let (_, before_inputs) = heap::take_peak();
        let last = blocks[depth + 1].clone();
        let ancestry = blocks[1..=depth].to_vec();
        let (_, base) = heap::take_peak();
        let (store, verdict) = store.certify_executed(last, ancestry).await.unwrap();
        let (peak, held) = heap::take_peak();
        verdict.unwrap();
        drop(store);
        (peak - base, held - before_inputs)
    })
}

/// Prints each path's peak and held heap, and the held heap per block and per path length
/// squared. The path is the `depth` blocks executed again and the block certified.
fn measure(kind: &str, depths: &[(usize, Blocks)]) {
    if !heap::alone() {
        // The heap counts are the whole process's: other tests running beside this one would
        // be counted too. CI runs nextest, which gives every test its own process.
        eprintln!("skipped: run under nextest, one test per process");
        return;
    }
    heap::enable();
    for &(depth, blocks) in depths {
        let (peak, held) = rebuild_peak(depth, blocks);
        let path = depth as isize + 1;
        eprintln!(
            "{kind} blocks, path {path}: peak {peak} B, held {held} B; held {} B per block, {} B per path squared",
            held / path,
            held / (path * path)
        );
    }
}

fn at(depths: &[usize], blocks: Blocks) -> Vec<(usize, Blocks)> {
    depths.iter().map(|&d| (d, blocks)).collect()
}

#[test]
fn rebuild_memory() {
    measure("ordinary", &at(&ORDINARY, Blocks::Ordinary));
}

/// About 1 GB per 64 blocks of requested heap.
#[test]
#[ignore = "measurement: several GB of heap"]
fn rebuild_memory_full_blocks() {
    measure("full", &at(&FULL, Blocks::Full));
}

/// About 1 GB at depth 4,096: the square term alone.
#[test]
#[ignore = "measurement: about 1 GB of heap"]
fn rebuild_memory_empty_blocks() {
    measure("empty", &at(&EMPTY, Blocks::Empty));
}

/// The proposer rule's K: K blocks near the cap, then empty ones.
#[test]
#[ignore = "measurement: about 1 GB of heap"]
fn rebuild_memory_full_then_empty() {
    let depths: Vec<_> = MIXED
        .iter()
        .map(|&(k, e)| (k + e, Blocks::FullThenEmpty(k)))
        .collect();
    measure("64 full then empty", &depths);
}
