//! Y5 step 8: the handover's blocks are on disk, and its heap grows with the span only by CW's
//! archive index, so it stays below 16 MiB + 64 bytes per block. Measured on CW's tokio runtime
//! over real files, since the deterministic runtime keeps its "disk" on the heap, and with the
//! production archive section size.

use super::{
    archive::{PRODUCTION_SECTION, TEST_SECTION},
    backfill::BACKFILL_BATCH,
    testing::*,
    *,
};
use crate::{
    heap,
    history::History,
    receipts,
    state::{State, scheme1, sync_fixtures::honest},
};
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic, tokio};
use commonware_storage::translator::EightCap;
use std::sync::atomic::Ordering;

/// Y5 step 8's bound: fixed heap, and heap per block of the span.
const FIXED: isize = 16 << 20;
const PER_BLOCK: isize = 64;

/// The two spans measured, in blocks, large enough that the per-block heap outweighs the fixed
/// heap at both; the growth per block is taken between them.
const SMALL: u64 = 131_072;
const LARGE: u64 = 393_216;

/// Genesis state's root in a header (`changes(0)`): every block here is empty, so it stays.
fn state_root() -> Digest {
    deterministic::Runner::default().start(|ctx| async move {
        let l = layout("genesis");
        let state = State::<_, EightCap, Sequential>::create(ctx.child("state"), &l, &changes(0))
            .await
            .unwrap();
        scheme1(&state.root())
    })
}

/// A young chain 0 … `span` − 1 of empty blocks whose headers chain by digest. Only X's
/// history root is real, since the handover reads no other.
fn young_chain(span: u64, state_root: &Digest) -> Vec<Retained> {
    let receipts_root = receipts::root(&[]);
    let zero = Digest::from([0; 32]);
    let mut blocks = Vec::new();
    let mut digests = Vec::new();
    let mut parent = zero;
    for height in 0..span - 1 {
        let roots = (&receipts_root, state_root, &zero);
        let header = header_bytes(height, &parent, roots, HEADER_PREFIX);
        parent = block::block_digest(&header);
        digests.push(parent);
        blocks.push(Retained {
            header,
            receipts: Vec::new(),
        });
    }
    let history_root = deterministic::Runner::default().start(|ctx| async move {
        let history = History::init(ctx.child("history"), "reference", Sequential)
            .await
            .unwrap();
        history.append_all(&digests).await.unwrap().root().unwrap()
    });
    let roots = (&receipts_root, state_root, &history_root);
    let header = header_bytes(span - 1, &parent, roots, HEADER_PREFIX);
    blocks.push(Retained {
        header,
        receipts: Vec::new(),
    });
    blocks
}

/// Peak heap during a handover of `blocks` (b = 0) on real files, and heap held once the store
/// is open, both above what was held before it began.
fn measure(blocks: Vec<Retained>) -> (isize, isize) {
    let x = blocks.len() as u64 - 1;
    let dir = std::env::temp_dir().join(format!(
        "kestrel-handover-memory-{}-{x}",
        std::process::id()
    ));
    let cfg = tokio::Config::new().with_storage_directory(dir.clone());
    let measured = tokio::Runner::new(cfg).start(|ctx| async move {
        let l = layout("peer");
        let peer = State::<_, EightCap, Sequential>::create(ctx.child("peer"), &l, &changes(0))
            .await
            .unwrap();
        let (peer, _) = honest(peer);
        let header = Header::decode(&blocks[x as usize].header).unwrap();
        let base = heap::live();
        heap::reset_peak();
        let mut handover = Handover::begin(ctx.child("handover"), &layout("node"), header, 0)
            .await
            .unwrap();
        handover.sync_state([peer]).await.unwrap();
        while let Some(next) = handover.next() {
            let low = (next + 1).saturating_sub(BACKFILL_BATCH as u64);
            let response = (low..=next)
                .rev()
                .map(|h| blocks[h as usize].clone())
                .collect();
            let Backfilled::Accepted(h) = handover.backfill(response).await.unwrap() else {
                unreachable!("an honest response was refused");
            };
            handover = h;
        }
        let Finished::Open(store) = handover.finish(Vec::new()).await.unwrap() else {
            unreachable!("a young chain needs no pins");
        };
        let measured = (heap::peak() - base, heap::live() - base);
        drop(store);
        measured
    });
    let _ = std::fs::remove_dir_all(dir);
    measured
}

#[test]
fn handover_memory_is_bounded() {
    if !cfg!(target_os = "linux") {
        // Validators run on Linux (decision 0008); CW's tokio storage has another blob
        // implementation elsewhere.
        eprintln!("skipped: measured on Linux only");
        return;
    }
    if !heap::alone() {
        // The heap counts are the whole process's: other tests running beside this one would
        // be counted too. CI runs nextest, which gives every test its own process.
        eprintln!("skipped: run under nextest, one test per process");
        return;
    }
    TEST_SECTION.store(PRODUCTION_SECTION, Ordering::Relaxed);
    let root = state_root();
    let (small_peak, small_held) = measure(young_chain(SMALL, &root));
    let (large_peak, large_held) = measure(young_chain(LARGE, &root));
    eprintln!(
        "span {SMALL}: peak {small_peak} held {small_held}; span {LARGE}: peak {large_peak} held {large_held}"
    );
    for (span, peak) in [(SMALL, small_peak), (LARGE, large_peak)] {
        let bound = FIXED + PER_BLOCK * span as isize;
        assert!(peak <= bound, "span {span}: peak {peak} > {bound}");
    }
    // Growth per block between the spans. The heap held once the store is open is the archive
    // index: it grows, within the bound. The peak grows no faster (8 bytes of slack for
    // rounding), so no step holds anything else per block of the span, even briefly.
    let peak_per_block = (large_peak - small_peak) / (LARGE - SMALL) as isize;
    let held_per_block = (large_held - small_held) / (LARGE - SMALL) as isize;
    assert!(
        held_per_block > 0 && held_per_block <= PER_BLOCK,
        "held {held_per_block} bytes per block"
    );
    assert!(
        peak_per_block <= held_per_block + 8,
        "peak {peak_per_block} bytes per block, index {held_per_block}"
    );
}
