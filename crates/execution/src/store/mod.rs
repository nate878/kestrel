//! Certification, commit and publication of blocks across the state QMDB, the history MMR, the
//! boundary record and the write-ahead log (storage spec G1–G5, Q4, M2).
//!
//! A block is certified once it passes block validity (execution BV1, V), is executed (its state
//! batch staged on its parent's, its history leaf staged and its receipt tree built) and every
//! header root is checked. Certification
//! writes nothing durable: the executed state is a memory cache (G1; decision 0034). A finalized
//! block, delivered in height order (G5), is written to the WAL and committed behind the
//! boundary record (G2), and published only after the stores commit (G3). [`Store::open`]
//! recovers the stores to the boundary, redoing at most that block's commit, before publishing
//! (G4).

mod archive;
#[cfg(test)]
mod archive_tests;
mod backfill;
#[cfg(test)]
mod backfill_tests;
mod block;
#[cfg(test)]
mod bounds_tests;
mod build;
#[cfg(test)]
mod build_tests;
#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod catchup_tests;
mod commit;
mod corrupt;
#[cfg(test)]
mod corrupt_tests;
#[cfg(test)]
mod crash_tests;
mod disk;
#[cfg(test)]
mod genesis_vector_tests;
mod handover;
#[cfg(test)]
mod handover_fault_tests;
#[cfg(test)]
mod handover_marker_fault_tests;
#[cfg(test)]
mod handover_marker_tests;
#[cfg(test)]
mod handover_memory_tests;
#[cfg(test)]
mod handover_tests;
mod input;
#[cfg(test)]
mod prune_tests;
#[cfg(test)]
mod pruned_floor_tests;
#[cfg(test)]
mod real_refusal_tests;
#[cfg(test)]
mod real_tests;
mod rebuild;
#[cfg(test)]
mod rebuild_memory_tests;
mod recent;
#[cfg(test)]
mod recent_tests;
mod recover;
#[cfg(test)]
mod restart_tests;
mod serve;
#[cfg(test)]
mod serve_tests;
mod sizes;
#[cfg(test)]
mod sync_serve_tests;
#[cfg(test)]
mod synced_entry_tests;
#[cfg(any(test, feature = "test-utils"))]
pub mod testing;
#[cfg(any(test, feature = "test-utils"))]
pub mod testing_chain;
#[cfg(test)]
mod tests;

use crate::{
    history::{self, History},
    ledger::validity::BlockReject,
    state::{self, State},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::sync::RwLock;
use kestrel_protocol::block::BlockError;
use std::{collections::BTreeMap, sync::Arc};

use archive::BlockArchive;
pub(crate) use archive::PRODUCTION_SECTION;
pub use archive::Retained;
pub use backfill::{BACKFILL_BATCH, Backfill, BackfillReject};
pub(crate) use block::decode_header;
pub use block::{Block, MAX_CHANGES, MAX_ENTRY_BYTES, MAX_RECEIPTS};
pub use build::EMPTY_PAST;
/// A synced entry's finalization bound, from the consensus crate that owns it (for the wallet,
/// which depends on this crate and not on consensus).
pub use kestrel_consensus::finalization::FINALIZATION_MAX;
// The protocol crate owns the HeaderV1 reader (protocol P6); the store uses it under this path.
pub use crate::ledger::validity::RECENT_HEIGHTS;
pub use disk::Boundary;
use disk::{BoundaryStore, Wal};
pub(crate) use disk::{MAX_REPLAY_BLOCKS, PAGE_SIZE};
pub use handover::{Backfilled, Finished, Handover, SPAN_MAX};
pub(crate) use kestrel_protocol::header::{
    HEADER_MAX, HEADER_PREFIX, HEADER_VERSION, Header, block_digest,
};
pub use serve::{Expired, ReceiptInputs, StateEvidence, StateInputs};

/// Retention pruning moves only to a multiple of this many heights, so it runs at most once per
/// period (R3). That bounds CW's persisted MMR pins, one entry per prune (F3). In M2, a
/// stand-in for the epoch boundary (M2 has one epoch); from M3, the epoch length L. A multiple
/// of the archive's section.
pub(crate) const PRODUCTION_PRUNE_PERIOD: u64 = 1 << 18;

/// Executed states held in memory in all, unless the path to the newest block a certification
/// executed is longer (storage Limits; decisions 0034, 0037). Past it, a leaf off that path is
/// evicted, lowest height first:
/// CW stages a child only while every unapplied ancestor's batch is held
/// (`qmdb/current/batch.rs`, `new_batch`), so each cached block's parent stays cached or
/// committed.
pub const MAX_EXECUTED: usize = 32;

/// Committed heights below the tip that marshal can deliver again: blocks it dispatched whose
/// acknowledgements it had not yet synced (G5 step 1; decision 0034). Marshal's
/// `max_pending_acks` in M1.
pub const MAX_PENDING_ACKS: u64 = 4;
#[cfg(not(test))]
pub(crate) const PRUNE_PERIOD: u64 = PRODUCTION_PRUNE_PERIOD;
#[cfg(test)]
pub(crate) const PRUNE_PERIOD: u64 = 8;
const _: () = assert!(PRUNE_PERIOD.is_multiple_of(archive::SECTION));
const _: () = assert!(PRODUCTION_PRUNE_PERIOD.is_multiple_of(PRODUCTION_SECTION));

/// What R3 keeps at a published tip: the lowest height `b`, the retention rule's raised so that
/// b … tip is at most [`SPAN_MAX`] heights and lowered to keep the [`Kept`] window (V2's, which
/// holds G5's acknowledgement window), and whether it was raised. A raised b means the
/// rule's window holds more than `SPAN_MAX` heights, and the node raises an alarm (R3,
/// wallet-trust RT1).
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retention {
    pub b: u64,
    pub capped: bool,
}

/// The heights below the tip that retention always keeps (R3): V2's window, which a block's
/// V2 walk reads down to, so a header missing there is corruption. It covers G5's
/// acknowledgement window, whose redelivered blocks are checked against the archive, and the
/// tip's parent, so a syncing node's range b … X − 1 is never empty (Y2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kept(u64);

const _: () = assert!(RECENT_HEIGHTS >= MAX_PENDING_ACKS);

impl Kept {
    /// V2's window: [`RECENT_HEIGHTS`] (12,000) heights.
    pub const V2: Self = Self(RECENT_HEIGHTS);

    /// A smaller window, at least G5's, for tests' short chains only: in unit tests and under
    /// `test-utils`, which CI's `release_has_no_test_utils` keeps out of the node's and the
    /// CLI's release builds.
    #[cfg(any(test, feature = "test-utils"))]
    pub const fn for_tests(heights: u64) -> Self {
        assert!(heights >= MAX_PENDING_ACKS);
        Self(heights)
    }
}

/// R3's bounds on the retention rule's `b` at `tip`: raised so that b … tip is at most
/// [`SPAN_MAX`] heights, and lowered to keep `kept` below the tip. A syncing node calls it at
/// X, so its span is at most `SPAN_MAX` (Y5).
pub fn retention(b: u64, tip: u64, kept: Kept) -> Retention {
    capped_at(b, tip, SPAN_MAX, kept)
}

fn capped_at(b: u64, tip: u64, cap: u64, kept: Kept) -> Retention {
    // tip + 1 − cap, without overflowing at the largest tip.
    let lowest = tip.saturating_sub(cap.saturating_sub(1));
    let window = tip.saturating_sub(kept.0);
    Retention {
        b: b.max(lowest).min(window),
        capped: b < lowest,
    }
}

/// Why a block's certification answers failure (G1). Nothing is written.
#[derive(Debug)]
pub enum Reject {
    HeaderLength(usize),
    HeaderVersion(u8),
    /// The bytes are not a block (protocol P1, P2).
    Block(BlockError),
    /// The block, or one of its transactions, is invalid (execution BV1, V).
    Invalid(BlockReject),
    /// The parent's executed state is not held, and the ancestry given does not lead from the
    /// committed block to it: the caller supplies the blocks from height `from` up (G1,
    /// execution AP5).
    MissingAncestry {
        from: u64,
    },
    /// The block's branch does not descend from the committed block (G1).
    ForeignBranch,
    /// The height is not the parent's plus one.
    Height,
    TooManyChanges(usize),
    TooManyReceipts(usize),
    /// The block's WAL entry exceeds `MAX_ENTRY_BYTES`.
    TooLarge(usize),
    /// A state value outside the bounds (Q1).
    Changes(state::Error),
    StateRoot,
    ReceiptsRoot,
    /// The MMR with the unfinalized ancestors staged does not hold `height` leaves with root
    /// `history_root` (M2).
    HistoryRoot,
}

#[derive(Debug)]
pub enum Error {
    State(state::Error),
    History(history::Error),
    Metadata {
        op: &'static str,
        source: commonware_storage::metadata::Error,
    },
    Wal {
        op: &'static str,
        source: commonware_storage::journal::Error,
    },
    Archive {
        op: &'static str,
        source: commonware_storage::archive::Error,
    },
    /// `create` found a data directory that is not empty.
    NotFresh,
    /// `create` was given a genesis block that fails certification.
    BadGenesis(Reject),
    /// `create` was given a genesis whose committee cannot run consensus (W1, P5).
    Genesis(crate::genesis::GenesisError),
    /// The stores disagree with the boundary record or the WAL: the node halts (Q4, G4).
    Corrupt(String),
    /// The node's own handover went wrong: a step out of order, or a store that is not X's
    /// (Y5). Never the peer's.
    Handover(&'static str),
    /// A handover could not list or remove a partition an earlier attempt left (Y5 step 0).
    Partition {
        op: &'static str,
        partition: String,
        source: commonware_runtime::Error,
    },
    /// A test stopped the store at this point, as a crash would.
    #[cfg(test)]
    Stopped(Point),
    /// A test stopped the handover after this step, as a crash would.
    #[cfg(test)]
    HandoverStopped(handover::Step),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::State(e) => write!(f, "{e}"),
            Self::History(e) => write!(f, "{e}"),
            Self::Metadata { op, source } => write!(f, "{op}: {source}"),
            Self::Wal { op, source } => write!(f, "{op}: {source}"),
            Self::Archive { op, source } => write!(f, "{op}: {source}"),
            Self::NotFresh => write!(f, "the data directory is not empty; wipe it"),
            Self::BadGenesis(r) => write!(f, "the genesis block fails certification: {r:?}"),
            Self::Genesis(e) => write!(f, "the genesis is refused: {e:?}"),
            Self::Corrupt(what) => write!(f, "storage is corrupt: {what}"),
            Self::Handover(what) => write!(f, "the sync handover failed: {what}"),
            Self::Partition {
                op,
                partition,
                source,
            } => {
                write!(f, "{op} {partition}: {source}")
            }
            #[cfg(test)]
            Self::Stopped(p) => write!(f, "stopped at {p:?}"),
            #[cfg(test)]
            Self::HandoverStopped(s) => write!(f, "handover stopped after {s:?}"),
        }
    }
}

impl std::error::Error for Error {}

/// Explicit backend corruption becomes [`Error::Corrupt`], keeping its context (G4).
impl From<state::Error> for Error {
    fn from(e: state::Error) -> Self {
        let corrupt = match &e {
            state::Error::Metadata { source, .. } => corrupt::metadata(source),
            state::Error::Qmdb { source, .. } => corrupt::qmdb(source),
            _ => false,
        };
        if corrupt {
            Self::Corrupt(e.to_string())
        } else {
            Self::State(e)
        }
    }
}

impl From<history::Error> for Error {
    fn from(e: history::Error) -> Self {
        match &e {
            history::Error::Merkle { source, .. } if corrupt::merkle(source) => {
                Self::Corrupt(e.to_string())
            }
            _ => Self::History(e),
        }
    }
}

/// The published tip: the block every reader and proof treats as current (G3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tip {
    pub header: Header,
}

/// A reader's handle on the published tip. It moves only after both stores commit, and never
/// backward (G3).
#[derive(Clone)]
pub struct Published(Arc<RwLock<Tip>>);

impl Published {
    pub fn tip(&self) -> Tip {
        *self.0.read()
    }

    fn set(&self, tip: Tip) {
        *self.0.write() = tip;
    }
}

/// The roots a block built on a given parent must carry (Q3: a proposer computes them from
/// batches staged on its parent's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roots {
    pub height: u64,
    pub state_root: Digest,
    pub receipts_root: Digest,
    pub history_root: Digest,
}

/// An executed block above the committed one, held only in memory (G1): its staged batches, the
/// history the next block must see, and its executed form, which its WAL entry and its child's
/// validity read (execution BV1).
struct Pending<S: Strategy> {
    header: Header,
    block: Block,
    state: state::Batch<S>,
    history: history::Batch<S>,
    /// m_{h+1}: the staged MMR's leaf count and root after this block's leaf (M2).
    history_next: (u64, Digest),
}

/// The points a crash test stops at: before and after G2 step 1's WAL write, after its boundary
/// record, and after each of G2 steps 2–5.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Point {
    BeforeWal,
    AfterWal,
    AfterBoundary,
    AfterHistory,
    AfterState,
    AfterArchive,
    AfterSize,
    AfterPublish,
}

/// Test-only faults.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Hooks {
    pub stop: Option<Point>,
    /// G2 expects a wrong canonical state root, as a CW bug would produce (Q4).
    pub wrong_root: bool,
    /// G2 expects a wrong history root after the append (M2).
    pub wrong_history_root: bool,
    /// Proof inputs read the archive as if it did not hold this height (fault injection, P4).
    pub hide_retained: Option<u64>,
    /// Runs once when the store reaches this point, without stopping it (fault injection).
    pub fault: Option<(Point, Box<dyn Fn() + Send + Sync>)>,
    /// R3's retention cap, smaller than [`SPAN_MAX`] so a test can reach it.
    pub retain_max: Option<u64>,
    /// How many times `prune_retained` pruned the state (Q8).
    pub state_prunes: u64,
}

/// One node's durable chain storage.
pub struct Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    state: State<E, T, S>,
    history: History<E, S>,
    boundary: BoundaryStore<E>,
    wal: Wal<E>,
    archive: BlockArchive<E>,
    /// The committed block; equal to the published tip outside `commit`.
    applied: Header,
    published: Published,
    /// Executed blocks above the committed one by (height, digest): the path to the newest block
    /// a certification executed, and others only while at most [`MAX_EXECUTED`] are held in
    /// all. A memory cache, never written (G1).
    pending: BTreeMap<(u64, Digest), Pending<S>>,
    /// The committed headers V2's walk reads (decision 0038).
    recent: recent::Index,
    rebuilds: rebuild::Rebuilds,
    /// The finalization in the synced entry the WAL held at open, if any (execution AP6).
    synced: Option<Vec<u8>>,
    /// Blocks the ledger executed, for the sim's execution-time charge (decision 0041, D-2).
    #[cfg(any(test, feature = "test-utils"))]
    executions: core::sync::atomic::AtomicU64,
    #[cfg(test)]
    pub(crate) hooks: Hooks,
}

impl<E, T, S> Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// How many blocks the ledger has executed in this process: each certification's blocks
    /// not already held, and the leader's fill (decision 0041, D-2). Only the sim reads it.
    #[cfg(any(test, feature = "test-utils"))]
    pub fn executions(&self) -> u64 {
        self.executions.load(core::sync::atomic::Ordering::Relaxed)
    }

    /// Counts one execution by the ledger.
    #[cfg(any(test, feature = "test-utils"))]
    pub(crate) fn executed(&self) {
        self.executions
            .fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }

    /// X's finalization, while the WAL held X's synced boundary entry at open (storage Y5):
    /// Simplex and marshal start from it or a newer one (execution AP6).
    pub fn synced_finalization(&self) -> Option<&[u8]> {
        self.synced.as_deref()
    }

    /// Whether the store holds the executed state of block `digest` at `height`: the committed
    /// block or a cached one (G1). A block on it certifies without its ancestry (AP5). One
    /// lookup by the cache's own key, in memory, so a poll costs the same at any stall depth.
    pub fn holds(&self, height: u64, digest: &Digest) -> bool {
        (self.applied.height == height && self.applied.digest == *digest)
            || self.pending.contains_key(&(height, *digest))
    }

    /// A handle on the published tip.
    pub fn published(&self) -> Published {
        self.published.clone()
    }

    /// The committed state; proofs are built against it only at the published tip (Q6).
    pub fn state(&self) -> &State<E, T, S> {
        &self.state
    }

    pub fn history(&self) -> &History<E, S> {
        &self.history
    }

    /// The committed block at `height` from the retained-block archive, if it is held (R3).
    pub async fn retained(&self, height: u64) -> Result<Option<Retained>, Error> {
        self.archive.get(height).await
    }

    /// The time of `digest` if it is a committed block in V2's index of the last 12,000
    /// heights: what a transaction's `recent` may name at admission (network T2; decision 0039).
    pub fn committed_recent(&self, digest: &Digest) -> Option<u64> {
        self.recent.time_of(digest)
    }

    /// The lowest height the retained-block archive holds.
    pub fn retained_from(&self) -> Option<u64> {
        self.archive.first()
    }

    /// Prunes below s, the multiple of [`PRUNE_PERIOD`] at or below `b` as [`retention`] gives
    /// it at the published tip (at most the tip's parent), once per period. While the archive
    /// or the history MMR still holds data below s, it prunes the state log to QMDB's inactivity
    /// floor (Q8), then the archive (its durable floor raised to s first), then the history MMR.
    /// So every block from s up is kept, a prune interrupted part-way is completed by the next
    /// call, CW's persisted MMR pins grow by one entry per period (R3, M3, F3), and the state log
    /// a restart replays stays bounded (F5). The node supplies `b` from its retention rule; it is first
    /// raised to keep at most [`SPAN_MAX`] heights, and the returned [`Retention`] says whether
    /// it was, and lowered to keep `kept` (V2's window in production; R3).
    pub async fn prune_retained(mut self, b: u64, kept: Kept) -> Result<(Self, Retention), Error> {
        let retention = capped_at(b, self.applied.height, self.retain_max(), kept);
        let start = retention.b / PRUNE_PERIOD * PRUNE_PERIOD;
        let archive_done = self.archive.floor().is_some_and(|floor| start <= floor)
            && self.archive.first().is_none_or(|first| start <= first);
        if !archive_done || self.history.oldest() < start {
            self.state = self.state.prune().await?;
            #[cfg(test)]
            {
                self.hooks.state_prunes += 1;
            }
        }
        if !archive_done {
            self.archive = self.archive.prune(start).await?;
        }
        if self.history.oldest() < start {
            self.history = self.history.prune(start).await?;
        }
        Ok((self, retention))
    }

    /// R3's retention cap: [`SPAN_MAX`], or a test's smaller one.
    fn retain_max(&self) -> u64 {
        #[cfg(test)]
        if let Some(cap) = self.hooks.retain_max {
            return cap;
        }
        SPAN_MAX
    }

    /// The executed blocks held in memory, by (height, digest).
    #[cfg(test)]
    pub(crate) fn pending_blocks(&self) -> Vec<(u64, Digest)> {
        self.pending.keys().copied().collect()
    }

    /// Stops here if a crash test asked to.
    fn stop_at(&self, point: Point) -> Result<(), Error> {
        #[cfg(test)]
        {
            if let Some((at, fault)) = &self.hooks.fault
                && *at == point
            {
                fault();
            }
            if self.hooks.stop == Some(point) {
                return Err(Error::Stopped(point));
            }
        }
        let _ = point;
        Ok(())
    }
}
