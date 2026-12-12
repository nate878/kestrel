//! Y1: state sync to a finalized header's `state_root`, from peers' offers (storage spec Y1;
//! CW `qmdb/sync`). CW's engine verifies operations only against the ops root it is given, so
//! everything it is given is checked against the header first: the canonical root through
//! scheme 1, the ops root through the witness, and the range through the last commit. A peer
//! that fails any check is dropped and the next is tried; nothing it sent is installed. A peer's
//! fault is never corruption: past the limits the sync fails and is reported.

use super::{
    CHUNK_BYTES, Db, Error, Family, KEY_BYTES, Key, Layout, State, VALUE_MAX, Value, config,
    config_partition, qmdb_config, scheme1, value_codec, window::Window,
};
use commonware_cryptography::{Sha256, sha256::Digest};
use commonware_parallel::Strategy;
use commonware_runtime::{Clock, Spawner, Supervisor};
use commonware_storage::{
    merkle::Location,
    qmdb::{
        ProofExt as _,
        any::ordered::variable::Operation,
        current::proof::OpsRootWitness,
        sync::{self, Request, Response, Source, Target},
    },
    translator::OrderedTranslator,
};
use commonware_utils::{NZU64, NZUsize, range::NonEmptyRange};
use core::{ops::Range, time::Duration};
use std::sync::Arc;

pub type Op = Operation<Family, Key, Value>;
pub type Witness = OpsRootWitness<Family, Digest>;

/// Operations per activity-bitmap chunk: a sync start is a multiple of it (Y1.2).
pub const CHUNK_OPS: u64 = (CHUNK_BYTES * 8) as u64;
/// CW's `max_outstanding_requests` (Limits).
pub const OUTSTANDING: usize = 4;
/// CW's `fetch_batch_size` (Limits).
pub const FETCH_BATCH: u64 = 1_024;
/// Operations past the contiguous prefix a request may start at (Limits).
pub const WINDOW: u64 = 8_192;
/// The largest encoded operation: a tag, a key, a value's length and bytes, and a location.
pub const OP_MAX: usize = 1 + KEY_BYTES + 5 + VALUE_MAX + 9;
/// Fetched-but-unapplied operations, and their bytes (Limits).
pub const BUFFERED_OPS_MAX: u64 = WINDOW + OUTSTANDING as u64 * FETCH_BATCH;
pub const BUFFERED_BYTES_MAX: usize = 64 << 20;
/// Per-request timeout, and the failed requests a peer may retry (Limits).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
pub const RETRIES_PER_PEER: u32 = 3;
/// Peers tried in one sync before it fails (Limits).
pub const PEERS_MAX: usize = 8;

const _: () = assert!(BUFFERED_OPS_MAX as usize * OP_MAX <= BUFFERED_BYTES_MAX);

/// What a peer offers to sync from (Y1.1): the canonical root r, the ops root o, the witness
/// that r commits to o, and the operation range [s, e).
#[derive(Clone, Debug)]
pub struct Offer {
    pub root: Digest,
    pub ops_root: Digest,
    pub witness: Witness,
    pub range: Range<u64>,
}

/// A peer to sync from: its offer and its CW source.
pub struct Peer<S> {
    pub offer: Offer,
    pub source: Arc<S>,
}

/// Why a peer was dropped (Y1). Each is the peer's fault, never corruption.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reject {
    /// scheme1(r) is not the header's `state_root`.
    RootNotInHeader,
    /// The witness does not show that r commits to o.
    BadWitness,
    /// s is not a multiple of [`CHUNK_OPS`], or [s, e) is empty.
    BadRange,
    /// The operation at e − 1 is not a verified commit whose floor is in [s, e).
    LastCommit(&'static str),
    /// A response over its bound, or one CW's engine refused.
    Response(&'static str),
    /// The peer failed or timed out past its retries.
    Source(String),
    /// CW's engine stopped with this peer.
    Engine(String),
    /// The rebuilt database's canonical root is not r.
    RootMismatch,
}

/// The sync failed: every peer tried was dropped, or the data directory refused.
#[derive(Debug)]
pub enum SyncError {
    /// Each tried peer's reason, in order; at most [`PEERS_MAX`].
    Failed(Vec<Reject>),
    State(Error),
}

impl From<Error> for SyncError {
    fn from(e: Error) -> Self {
        todo!("red: state sync")
    }
}

impl<E, T, S> State<E, T, S>
where
    E: commonware_storage::Context + Spawner + Clock + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Syncs state to `state_root`, a finalized header's (Y1), trying `peers` in order, at most
    /// [`PEERS_MAX`]. The configuration ID is recorded only once a database is installed, so
    /// an interrupted sync is resumed by calling this again (CW's sync reuses what it holds).
    /// Returns the state and the reasons the peers before the successful one were dropped.
    pub async fn sync<P>(
        context: E,
        layout: &Layout<T, S>,
        state_root: &Digest,
        peers: impl IntoIterator<Item = Peer<P>>,
    ) -> Result<(Self, Vec<Reject>), SyncError>
    where
        P: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
    {
        todo!("red: state sync")
    }
}

/// One peer: its offer checked against the header, its last commit, the replay, the install.
async fn attempt<E, T, S, P>(
    context: E,
    layout: &Layout<T, S>,
    state_root: &Digest,
    peer: Peer<P>,
) -> Result<Db<E, T, S>, Reject>
where
    E: commonware_storage::Context + Spawner + Clock + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    P: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
{
        todo!("red: state sync")
    }

/// Y1.1 and Y1.2's alignment: r is the header's, o is r's, and [s, e) is non-empty and starts
/// on a chunk.
pub(crate) fn check_offer(offer: &Offer, state_root: &Digest) -> Result<(), Reject> {
        todo!("red: state sync")
    }

/// Y1.2: the operation at e − 1, proved against o at exactly e leaves, is a commit whose floor
/// is in [s, e), so every active operation lies in [s, e).
pub(crate) async fn last_commit<E: Clock, P>(
    window: &Window<E, P>,
    offer: &Offer,
) -> Result<(), Reject>
where
    P: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
{
        todo!("red: state sync")
    }

/// The last operation is a commit with s ≤ floor < e.
pub(crate) fn check_floor(op: &Op, start: u64, end: u64) -> Result<(), Reject> {
        todo!("red: state sync")
    }

/// Y1.3: CW's Current sync to (o, [s, e)) through the window. Returns the database and the
/// most operations and bytes the window held past its prefix.
pub(crate) async fn replay<E, T, S, P>(
    context: E,
    layout: &Layout<T, S>,
    offer: &Offer,
    window: Window<E, P>,
) -> Result<(Db<E, T, S>, (u64, usize)), Reject>
where
    E: commonware_storage::Context + Spawner + Clock + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    P: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
{
        todo!("red: state sync")
    }

/// Y1.4: the rebuilt database is installed only if its canonical root is r; otherwise it is
/// discarded.
pub(crate) async fn install<E, T, S>(db: Db<E, T, S>, root: &Digest) -> Result<Db<E, T, S>, Reject>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
        todo!("red: state sync")
    }
