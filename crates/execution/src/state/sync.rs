//! Y1: state sync to a finalized header's `state_root`, from peers' offers (storage spec Y1;
//! CW `qmdb/sync`). CW's engine verifies operations only against the ops root it is given, so
//! everything it is given is checked against the header first: the canonical root through
//! scheme 1, the ops root through the witness, and the range through the last commit. A peer
//! that fails any check is dropped and the next is tried; nothing it sent is installed. A peer's
//! fault is never corruption: past the limits the sync fails and is reported.

use super::{
    CHUNK_BYTES, Db, Error, Family, KEY_BYTES, Key, Layout, PINNED, QmdbError, State, VALUE_MAX,
    Value, config, config_partition, qmdb, qmdb_config, scheme1, value_codec, window::Window,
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
/// CW's `fetch_batch_size` (Limits): the most operations whose CW response bound,
/// `max_response_size(n, OP_MAX)`, fits one sync frame with the resolver's framing (decision
/// 0053, D-3; `largest_sync_reply_fits_the_channel` in the node).
pub const FETCH_BATCH: u64 = 129;
/// Operations past the contiguous prefix a request may start at (Limits).
pub const WINDOW: u64 = 8_192;
/// The largest encoded operation, an update: a tag, a key, a value's length and bytes, and the
/// next key. A commit (a tag, an optional value and a location) is smaller.
pub const OP_MAX: usize = 1 + KEY_BYTES + 5 + VALUE_MAX + KEY_BYTES;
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
        Self::State(e)
    }
}

/// How one peer's attempt ended without a database: the peer's fault, or the node's.
#[derive(Debug)]
pub(crate) enum Failure {
    Peer(Reject),
    /// A local storage error: it stops the sync, whichever peer was being tried.
    Local(Error),
}

impl From<Reject> for Failure {
    fn from(reject: Reject) -> Self {
        Self::Peer(reject)
    }
}

impl<E, T, S> State<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Y6.1: what this state offers a syncing node: r, o, w and [s, e), from its sync boundary
    /// to its operation count.
    pub fn offer(&self) -> Offer {
        Offer {
            root: self.db.root(),
            ops_root: self.db.ops_root(),
            witness: self.db.ops_root_witness().clone(),
            range: *self.db.sync_boundary()..*self.db.bounds().end,
        }
    }
}

/// Y6.2–Y6.3: a state serves CW's sync requests from its database. Each request names its
/// size, so a commit between two requests changes no reply. A batch is cut to [`FETCH_BATCH`],
/// so one read is bounded whatever a peer asks.
impl<E, T, S> Source for State<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    type Family = Family;
    type Digest = Digest;
    type Op = Op;
    type Error = QmdbError;

    async fn serve(&self, request: Request<Family>) -> sync::source::Result<Self> {
        let request = match request {
            Request::Operations {
                size,
                start,
                max_ops,
            } => Request::Operations {
                size,
                start,
                max_ops: max_ops.min(NZU64!(FETCH_BATCH)),
            },
            boundary => boundary,
        };
        self.db.serve(request).await
    }
}

impl<E, T, S> State<E, T, S>
where
    E: commonware_storage::Context + Spawner + Clock + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Syncs state to `state_root`, a finalized header's (Y1), trying `peers` in order, at most
    /// [`PEERS_MAX`]. No configuration ID is recorded: the handover records it last (Y1.4, Y5),
    /// so an interrupted sync is resumed by calling this again (CW's sync reuses what it holds).
    /// Returns the state and the reasons the peers before the successful one were dropped.
    /// Only `Handover::sync_state` calls it, after `begin`'s staging marker (Y5 step 0).
    pub(crate) async fn sync<P>(
        context: E,
        layout: &Layout<T, S>,
        state_root: &Digest,
        peers: impl IntoIterator<Item = Peer<P>>,
    ) -> Result<(Self, Vec<Reject>), SyncError>
    where
        P: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
    {
        // Another binary's unfinished handover is not this format's (Y5 step 0).
        let partition = config_partition(&layout.prefix);
        if let Some(stored) = config::staging(context.child("config"), partition).await?
            && stored != PINNED.id()
        {
            return Err(Error::StagingMismatch {
                stored,
                expected: PINNED.id(),
            }
            .into());
        }
        let mut dropped = Vec::new();
        for peer in peers.into_iter().take(PEERS_MAX) {
            match attempt(context.child("attempt"), layout, state_root, peer).await {
                Ok(db) => return Ok((Self { db }, dropped)),
                Err(Failure::Peer(reject)) => dropped.push(reject),
                Err(Failure::Local(e)) => return Err(SyncError::State(e)),
            }
        }
        Err(SyncError::Failed(dropped))
    }
}

/// One peer: its offer checked against the header, its last commit, the replay, the install.
async fn attempt<E, T, S, P>(
    context: E,
    layout: &Layout<T, S>,
    state_root: &Digest,
    peer: Peer<P>,
) -> Result<Db<E, T, S>, Failure>
where
    E: commonware_storage::Context + Spawner + Clock + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    P: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
{
    let Peer { offer, source } = peer;
    check_offer(&offer, state_root)?;
    let window = Window::new(context.child("window"), source, offer.range.start);
    last_commit(&window, &offer).await?;
    let db = replay(context, layout, &offer, window).await?;
    install(db, &offer.root).await
}

/// Y1.1 and Y1.2's alignment: r is the header's, o is r's, and [s, e) is non-empty and starts
/// on a chunk.
pub(crate) fn check_offer(offer: &Offer, state_root: &Digest) -> Result<(), Reject> {
    if scheme1(&offer.root) != *state_root {
        return Err(Reject::RootNotInHeader);
    }
    if !offer.witness.verify::<Sha256>(&offer.ops_root, &offer.root) {
        return Err(Reject::BadWitness);
    }
    if offer.range.is_empty() || !offer.range.start.is_multiple_of(CHUNK_OPS) {
        return Err(Reject::BadRange);
    }
    Ok(())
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
    let Range { start, end } = offer.range;
    let request = Request::Operations {
        size: Location::new(end),
        start: Location::new(end - 1),
        max_ops: NZU64!(1),
    };
    let Response::Operations { proof, operations } = window.fetch(request).await? else {
        return Err(Reject::LastCommit("not an operations response"));
    };
    if *proof.leaves != end {
        return Err(Reject::LastCommit("the proof's leaf count is not e"));
    }
    let [op] = operations.as_slice() else {
        return Err(Reject::LastCommit("not exactly one operation"));
    };
    if !proof.verify::<Sha256, Op>(Location::new(end - 1), [op], &offer.ops_root) {
        return Err(Reject::LastCommit("the proof does not verify against o"));
    }
    check_floor(op, start, end)
}

/// The last operation is a commit with s ≤ floor < e.
pub(crate) fn check_floor(op: &Op, start: u64, end: u64) -> Result<(), Reject> {
    let Operation::Commit(_, floor) = op else {
        return Err(Reject::LastCommit("not a commit"));
    };
    if **floor < start {
        return Err(Reject::LastCommit("the floor is below s"));
    }
    if **floor >= end {
        return Err(Reject::LastCommit("the floor is at or past e"));
    }
    Ok(())
}

/// Y1.3: CW's Current sync to (o, [s, e)) through the window.
pub(crate) async fn replay<E, T, S, P>(
    context: E,
    layout: &Layout<T, S>,
    offer: &Offer,
    window: Window<E, P>,
) -> Result<Db<E, T, S>, Failure>
where
    E: commonware_storage::Context + Spawner + Clock + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    P: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
{
    let config = sync_config(context, layout, offer, Arc::new(window))?;
    // Everything CW stores came verified against o, so a database error is local.
    sync::sync(config).await.map_err(|e| match e {
        sync::Error::Database(source) => Failure::Local(qmdb("state sync")(source)),
        sync::Error::Source(dropped) => Failure::Peer(dropped.0),
        sync::Error::Engine(sync::EngineError::InvalidResponse) => {
            Failure::Peer(Reject::Response("refused by CW's engine"))
        }
        sync::Error::Engine(e) => Failure::Peer(Reject::Engine(e.to_string())),
    })
}

/// CW's sync configuration for the offer's target, within the Limits table.
pub(crate) fn sync_config<E, T, S, P>(
    context: E,
    layout: &Layout<T, S>,
    offer: &Offer,
    source: P,
) -> Result<sync::Config<Db<E, T, S>, P>, Reject>
where
    E: commonware_storage::Context + Spawner + Clock + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    P: Source<Family = Family, Op = Op, Digest = Digest>,
{
    let range =
        NonEmptyRange::new(Location::new(offer.range.start)..Location::new(offer.range.end))
            .map_err(|_| Reject::BadRange)?;
    Ok(sync::Config {
        context: context.child("sync"),
        source,
        target: Target {
            root: offer.ops_root,
            range,
        },
        max_outstanding_requests: NZUsize!(OUTSTANDING),
        fetch_batch_size: NZU64!(FETCH_BATCH),
        apply_batch_size: NZU64!(FETCH_BATCH),
        db_config: qmdb_config(layout, value_codec()),
        update_rx: None,
        finish_rx: None,
        reached_target_tx: None,
    })
}

/// Y1.4: the rebuilt database is installed only if its canonical root is r; otherwise it is
/// discarded.
pub(crate) async fn install<E, T, S>(db: Db<E, T, S>, root: &Digest) -> Result<Db<E, T, S>, Failure>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    if db.root() == *root {
        return Ok(db);
    }
    db.destroy()
        .await
        .map_err(|e| Failure::Local(qmdb("discard a mismatched sync")(e)))?;
    Err(Failure::Peer(Reject::RootMismatch))
}
