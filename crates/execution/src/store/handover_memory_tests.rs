//! Y5 step 8: the handover's blocks are on disk, and its requested heap stays below 64 MiB + 96
//! bytes per block of the span (the larger of this and an earlier attempt's). Measured phase by
//! phase on CW's tokio runtime over real files, since the deterministic runtime keeps its
//! "disk" on the heap, and with the production archive section size.

use super::{
    archive::{PRODUCTION_SECTION, TEST_SECTION},
    backfill::BACKFILL_BATCH,
    block::MAX_RECEIPTS,
    handover::Step,
    testing::*,
    *,
};
use crate::{
    heap,
    history::History,
    receipts::{self, Receipt},
    state::{Db, Peer, State, scheme1, sync_fixtures::honest},
};
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic, tokio};
use commonware_storage::translator::EightCap;
use std::sync::{Arc, Mutex, atomic::Ordering};

/// Y5 step 8's bound: fixed requested heap, and requested heap per block of the span.
const FIXED: isize = 64 << 20;
const PER_BLOCK: isize = 96;

/// The spans measured, in blocks. `LARGE`'s last block finds CW's key table three-quarters full
/// at 2¹⁷ slots, so it doubles the table, holding both for a moment.
const SMALL: u64 = 32_768;
const LARGE: u64 = 3 << 15 | 1;

/// The full run: a span of `FULL_SPAN` blocks whose top `FULL_TOP` hold `MAX_RECEIPTS` each, so
/// two backfill responses are as large as Y3 allows.
const FULL_SPAN: u64 = 2_048;
const FULL_TOP: u64 = 2 * BACKFILL_BATCH as u64;

/// Genesis state's root in a header (`changes(0)`): every block here leaves the state alone.
fn state_root() -> Digest {
    deterministic::Runner::default().start(|ctx| async move {
        let l = layout("genesis");
        let state = State::<_, EightCap, Sequential>::create(ctx.child("state"), &l, &changes(0))
            .await
            .unwrap();
        scheme1(&state.root())
    })
}

/// `MAX_RECEIPTS` receipts for block `height`.
fn full_receipts(height: u64) -> Vec<Receipt> {
    (0..MAX_RECEIPTS as u64)
        .map(|j| {
            let seed = h("full", height << 16 | j);
            core::array::from_fn(|k| if k == 0 { 0x01 } else { seed[k % 32] })
        })
        .collect()
}

/// A young chain 0 … `span` − 1 whose headers chain by digest, the top `full` blocks with
/// `MAX_RECEIPTS` receipts and the rest empty, and the history's pins at `pins_at`. Only X's
/// history root is real, since the handover reads no other.
fn young_chain(span: u64, full: u64, pins_at: u64) -> (Vec<Retained>, Vec<Digest>) {
    let state_root = state_root();
    let zero = Digest::from([0; 32]);
    let block = |height: u64, parent: &Digest, history_root: &Digest| {
        let receipts = if height + full >= span {
            full_receipts(height)
        } else {
            Vec::new()
        };
        let roots = (&receipts::root(&receipts), &state_root, history_root);
        let header = header_bytes(height, parent, roots, HEADER_PREFIX);
        Retained { header, receipts }
    };
    let mut blocks = Vec::new();
    let mut digests = Vec::new();
    let mut parent = zero;
    for height in 0..span - 1 {
        let retained = block(height, &parent, &zero);
        parent = block::block_digest(&retained.header);
        digests.push(parent);
        blocks.push(retained);
    }
    let (history_root, pins) = deterministic::Runner::default().start(|ctx| async move {
        let history = History::init(ctx.child("history"), "reference", Sequential)
            .await
            .unwrap();
        let history = history.append_all(&digests).await.unwrap();
        (
            history.root().unwrap(),
            history.pins(pins_at).await.unwrap(),
        )
    });
    blocks.push(block(span - 1, &parent, &history_root));
    (blocks, pins)
}

/// An earlier attempt at the same X: from `b`, stopped once its history was written.
struct Earlier<'a> {
    b: u64,
    pins: &'a [Digest],
}

/// The peak requested heap of each phase of one handover, above what was held before it, and
/// the heap held once the store is open.
#[derive(Debug)]
struct Phases {
    peaks: Vec<(&'static str, isize)>,
    held: isize,
}

impl Phases {
    fn get(&self, phase: &str) -> isize {
        self.peaks
            .iter()
            .find(|(p, _)| *p == phase)
            .map_or(0, |(_, peak)| *peak)
    }
}

async fn peer(
    ctx: &tokio::Context,
    label: &'static str,
) -> Peer<Db<tokio::Context, EightCap, Sequential>> {
    let l = layout(label);
    let state = State::<_, EightCap, Sequential>::create(ctx.child(label), &l, &changes(0))
        .await
        .unwrap();
    honest(state).0
}

type TokioHandover = Handover<tokio::Context, EightCap, Sequential>;

async fn backfill(mut handover: TokioHandover, blocks: &[Retained], b: u64) -> TokioHandover {
    while let Some(next) = handover.next() {
        let low = (next + 1).saturating_sub(BACKFILL_BATCH as u64).max(b);
        let response = (low..=next)
            .rev()
            .map(|h| blocks[h as usize].clone())
            .collect();
        let Backfilled::Accepted(h) = handover.backfill(response).await.unwrap() else {
            unreachable!("an honest response was refused");
        };
        handover = h;
    }
    handover
}

/// One handover of `blocks` (X is the last) from `b`, after `earlier` if any, measured.
fn measure(blocks: &[Retained], b: u64, pins: &[Digest], earlier: Option<Earlier>) -> Phases {
    let x = blocks.len() as u64 - 1;
    let header = Header::decode(&blocks[x as usize].header).unwrap();
    let dir = std::env::temp_dir().join(format!(
        "kestrel-handover-memory-{}-{x}-{b}",
        std::process::id()
    ));
    let cfg = tokio::Config::new().with_storage_directory(dir.clone());
    let phases = tokio::Runner::new(cfg).start(|ctx| async move {
        let node = layout("node");
        if let Some(Earlier { b, pins }) = earlier {
            let mut handover = Handover::begin(ctx.child("earlier"), &node, header, b)
                .await
                .unwrap();
            handover
                .sync_state([peer(&ctx, "earlier_peer").await])
                .await
                .unwrap();
            let mut handover = backfill(handover, blocks, b).await;
            handover.stop = Some(Step::History);
            let stopped = handover.finish(pins.to_vec()).await;
            assert!(matches!(
                stopped,
                Err(Error::HandoverStopped(Step::History))
            ));
        }
        let peer = peer(&ctx, "peer").await;
        let steps = Arc::new(Mutex::new(Vec::with_capacity(4_096)));
        let mut peaks = Vec::with_capacity(16);
        let base = heap::live();
        heap::reset_peak();
        let mut handover = Handover::begin(ctx.child("handover"), &node, header, b)
            .await
            .unwrap();
        handover.sync_state([peer]).await.unwrap();
        peaks.push(("begin and state", heap::peak() - base));
        heap::reset_peak();
        let record = Arc::clone(&steps);
        handover.hook = Some(Box::new(move |step| {
            record.lock().unwrap().push((step, heap::peak() - base));
            heap::reset_peak();
        }));
        let handover = backfill(handover, blocks, b).await;
        let Finished::Open(store) = handover.finish(pins.to_vec()).await.unwrap() else {
            unreachable!("an honest peer's pins were refused");
        };
        peaks.push(("open", heap::peak() - base));
        let held = heap::live() - base;
        drop(store);
        for (step, peak) in steps.lock().unwrap().iter() {
            let phase = match step {
                Step::Backfilled => "responses",
                Step::History => "history",
                Step::Leaf => "leaf",
                Step::Wal => "wal",
                Step::Boundary => "boundary",
                Step::Id => "id",
            };
            match peaks.iter_mut().find(|(p, _)| *p == phase) {
                Some((_, most)) => *most = (*most).max(*peak),
                None => peaks.push((phase, *peak)),
            }
        }
        Phases { peaks, held }
    });
    let _ = std::fs::remove_dir_all(dir);
    phases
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
    let b_small = LARGE - SMALL;
    let (blocks, pins) = young_chain(LARGE, 0, b_small);
    let (full, _) = young_chain(FULL_SPAN, FULL_TOP, 0);
    let earlier = || Some(Earlier { b: 0, pins: &[] });
    let small = measure(&blocks, b_small, &pins, None);
    let large = measure(&blocks, 0, &[], None);
    let runs = [
        ("small", SMALL, &small),
        ("large", LARGE, &large),
        ("full responses", FULL_SPAN, &measure(&full, 0, &[], None)),
        ("resumed", LARGE, &measure(&blocks, 0, &[], earlier())),
        (
            "retry, smaller",
            LARGE,
            &measure(&blocks, b_small, &pins, earlier()),
        ),
    ];
    for (run, span, phases) in runs {
        eprintln!("{run}: {phases:?}");
        let bound = FIXED + PER_BLOCK * span as isize;
        for (phase, peak) in &phases.peaks {
            assert!(*peak <= bound, "{run}, {phase}: {peak} > {bound}");
        }
    }
    // Between the fresh runs: the heap the open store holds, the archive index, grows within
    // the bound per block; the history phase's peak grows no faster (8 bytes of slack), so it
    // holds nothing else per block of the span, even briefly.
    let per_block = |a: isize, b: isize| (b - a) / (LARGE - SMALL) as isize;
    let held = per_block(small.held, large.held);
    let history = per_block(small.get("history"), large.get("history"));
    eprintln!("per block: held {held}, history {history}");
    assert!(held > 0 && held <= PER_BLOCK, "held {held} bytes per block");
    assert!(
        history <= held + 8,
        "history {history} bytes per block, index {held}"
    );
}
