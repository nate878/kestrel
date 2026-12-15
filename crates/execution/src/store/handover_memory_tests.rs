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
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, atomic::Ordering},
};

/// Y5 step 8's bound: fixed requested heap, and requested heap per block of the span.
const FIXED: isize = 64 << 20;
const PER_BLOCK: isize = 96;

/// The spans measured, in blocks. In `LARGE`, the two oldest responses are full, and the first
/// block of the last one is the archive's 98,305th: it finds CW's key table three-quarters full
/// at 2¹⁷ slots, so it doubles the table, holding both for a moment, while the response is held.
const SMALL: u64 = 32_768;
const LARGE: u64 = 385 * BACKFILL_BATCH as u64;
const FULL: u64 = 2 * BACKFILL_BATCH as u64;
const DOUBLING_RESPONSE: usize = 384;

/// The largest header G1 allows.
const HEADER_MAX: usize = 1_024;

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

/// A young chain 0 … `span` − 1 whose headers chain by digest, the oldest `full` blocks as large
/// as G1 allows and the rest empty, and the history's pins at `pins_at`. Only X's history root
/// is real, since the handover reads no other.
fn young_chain(span: u64, full: u64, pins_at: u64) -> (Vec<Retained>, Vec<Digest>) {
    let state_root = state_root();
    let zero = Digest::from([0; 32]);
    let block = |height: u64, parent: &Digest, history_root: &Digest| {
        let (receipts, len) = if height < full {
            (full_receipts(height), HEADER_MAX)
        } else {
            (Vec::new(), HEADER_PREFIX)
        };
        let roots = (&receipts::root(&receipts), &state_root, history_root);
        let header = header_bytes(height, parent, roots, len);
        Retained { header, receipts }
    };
    let mut blocks = Vec::new();
    let mut digests = Vec::new();
    let mut parent = zero;
    for height in 0..span - 1 {
        let retained = block(height, &parent, &zero);
        parent = block_digest(&retained.header);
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

/// A data directory for one case, created new (never one left by an earlier process) and
/// removed even on a panic.
struct TempDir(PathBuf);

impl TempDir {
    fn new(case: &str) -> Self {
        let pid = std::process::id();
        for n in 0.. {
            let name = format!("kestrel-handover-memory-{pid}-{case}-{n}");
            let path = std::env::temp_dir().join(name);
            let created = std::fs::create_dir(&path);
            if matches!(&created, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists) {
                continue;
            }
            created.expect("create a temporary data directory");
            return Self(path);
        }
        unreachable!("no free directory name")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An earlier attempt at the same X: from `b`, stopped once its history was written.
struct Earlier<'a> {
    b: u64,
    pins: &'a [Digest],
}

/// One handover measured: each phase's peak requested heap above what was held before it, the
/// history phase's peak above what was held when it began, and what the open store holds.
#[derive(Debug)]
struct Phases {
    peaks: Vec<(&'static str, isize)>,
    responses: Vec<isize>,
    history_above_entry: Option<isize>,
    held: isize,
}

async fn peer(
    ctx: &tokio::Context,
    label: &'static str,
) -> Peer<Db<tokio::Context, EightCap, Sequential>> {
    let l = layout(label);
    let state = State::<_, EightCap, Sequential>::create(ctx.child(label), &l, &changes(0))
        .await
        .unwrap();
    honest(state).await.0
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
fn measure(
    case: &str,
    blocks: &[Retained],
    b: u64,
    pins: &[Digest],
    earlier: Option<Earlier>,
) -> Phases {
    let x = blocks.len() as u64 - 1;
    let header = Header::decode(&blocks[x as usize].header).unwrap();
    let dir = TempDir::new(case);
    let cfg = tokio::Config::new().with_storage_directory(dir.0.clone());
    tokio::Runner::new(cfg).start(|ctx| async move {
        let node = layout("node");
        if let Some(Earlier { b, pins }) = earlier {
            let mut handover =
                Handover::begin(ctx.child("earlier"), &node, header, b, Kept::for_tests(4))
                    .await
                    .unwrap();
            let peer = peer(&ctx, "earlier_peer").await;
            handover.sync_state(peer).await.unwrap();
            let mut handover = backfill(handover, blocks, b).await;
            handover.stop = Some(Step::History);
            let stopped = handover
                .finish(pins.to_vec(), finalization(&header.digest))
                .await;
            assert!(matches!(
                stopped,
                Err(Error::HandoverStopped(Step::History))
            ));
        }
        let peer = peer(&ctx, "peer").await;
        let steps = Arc::new(Mutex::new(Vec::with_capacity(4_096)));
        let mut peaks = Vec::with_capacity(16);
        let (_, base) = heap::take_peak();
        let mut handover =
            Handover::begin(ctx.child("handover"), &node, header, b, Kept::for_tests(4))
                .await
                .unwrap();
        handover.sync_state(peer).await.unwrap();
        peaks.push(("begin and state", heap::take_peak().0 - base));
        let record = Arc::clone(&steps);
        handover.hook = Some(Box::new(move |step| {
            let (peak, live) = heap::take_peak();
            record
                .lock()
                .unwrap()
                .push((step, peak - base, live - base));
        }));
        let handover = backfill(handover, blocks, b).await;
        let Finished::Open(store) = handover
            .finish(pins.to_vec(), finalization(&header.digest))
            .await
            .unwrap()
        else {
            unreachable!("an honest peer's pins were refused");
        };
        let (open, held) = heap::take_peak();
        peaks.push(("open", open - base));
        drop(store);
        let steps = steps.lock().unwrap();
        let mut responses = Vec::new();
        let mut history_above_entry = None;
        let mut entry = 0;
        for &(step, peak, live) in steps.iter() {
            let phase = match step {
                Step::Backfilled => {
                    responses.push(peak);
                    "responses"
                }
                Step::History => {
                    history_above_entry = Some(peak - entry);
                    "history"
                }
                Step::Leaf => "leaf",
                Step::Wal => "wal",
                Step::Boundary => "boundary",
                Step::Id => "id",
            };
            entry = live;
            match peaks.iter_mut().find(|(p, _)| *p == phase) {
                Some((_, most)) => *most = (*most).max(peak),
                None => peaks.push((phase, peak)),
            }
        }
        Phases {
            peaks,
            responses,
            history_above_entry,
            held: held - base,
        }
    })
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
    heap::enable();
    TEST_SECTION.store(PRODUCTION_SECTION, Ordering::Relaxed);
    let b_small = LARGE - SMALL;
    let (blocks, pins) = young_chain(LARGE, FULL, b_small);
    let earlier = || Some(Earlier { b: 0, pins: &[] });
    let small = measure("small", &blocks, b_small, &pins, None);
    let large = measure("large", &blocks, 0, &[], None);
    let runs = [
        ("small", SMALL, &small),
        ("large", LARGE, &large),
        (
            "resumed",
            LARGE,
            &measure("resumed", &blocks, 0, &[], earlier()),
        ),
        (
            "retry, smaller",
            LARGE,
            &measure("retry", &blocks, b_small, &pins, earlier()),
        ),
    ];
    for (run, span, phases) in runs {
        eprintln!("{run}: {:?}", phases.peaks);
        let bound = FIXED + PER_BLOCK * span as isize;
        for (phase, peak) in &phases.peaks {
            assert!(*peak <= bound, "{run}, {phase}: {peak} > {bound}");
        }
    }
    // The large run's doubling response is its largest: the old and new tables beside a full
    // response, at least the old table's 2¹⁷ 12-byte slots above the full response before it.
    let r = &large.responses;
    let most = (0..r.len()).max_by_key(|&i| r[i]).unwrap();
    eprintln!(
        "large: responses {}, the largest {most}: {:?}",
        r.len(),
        &r[most - 1..=most]
    );
    assert_eq!(most, DOUBLING_RESPONSE);
    assert!(
        r[most] - r[most - 1] >= 12 << 17,
        "{:?}",
        &r[most - 1..=most]
    );
    let blocks = (LARGE - SMALL) as isize;
    // What the open store holds, the archive index, grows with the span, within the bound.
    let held = large.held - small.held;
    eprintln!(
        "held: {} and {}; {held} bytes over {blocks} blocks",
        small.held, large.held
    );
    assert!(
        held > 0 && held <= PER_BLOCK * blocks,
        "held grew {held} bytes"
    );
    // The history phase holds nothing per block of the span above what it began with, even
    // briefly: between the fresh runs it grows by at most 8 bytes per block (history files).
    let above = |p: &Phases| p.history_above_entry.expect("a history phase was measured");
    let history = above(&large) - above(&small);
    eprintln!(
        "history above entry: {} and {}; {history} bytes over {blocks} blocks",
        above(&small),
        above(&large)
    );
    assert!(history <= 8 * blocks, "history grew {history} bytes");
}
