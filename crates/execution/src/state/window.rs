//! Y1.3: the sync source in front of one peer. It holds a request that starts more than
//! [`WINDOW`] operations past the contiguous prefix already returned to CW's engine until that
//! prefix catches up, so a peer answering far-ahead requests (or short batches) cannot grow the
//! fetched-but-unapplied buffer past the Limits table's caps. It also bounds each request's
//! time and the peer's retries, and each response's size.

use super::Family;
use super::sync::{FETCH_BATCH, OP_MAX, Op, REQUEST_TIMEOUT, RETRIES_PER_PEER, Reject, WINDOW};
use commonware_codec::EncodeSize as _;
use commonware_cryptography::sha256::Digest;
use commonware_runtime::Clock;
use commonware_storage::qmdb::sync::{Request, Response, Source, source};
use commonware_utils::channel::watch;
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

/// What the source has returned to the engine, as merged ranges `start -> (end, bytes)`, and
/// the lowest operations request the engine has made. The engine asks for the next gap past
/// its journal tip (CW `qmdb/sync/engine.rs:366-417`), so that lowest request is its tip when
/// the sync started or resumed; the contiguous prefix is measured from there.
struct Returned {
    start: u64,
    base: Option<u64>,
    ranges: BTreeMap<u64, (u64, usize)>,
    /// The most operations and bytes ever held past the prefix (for the tests).
    peak_ops: u64,
    peak_bytes: usize,
}

impl Returned {
    /// The end of the contiguous run returned from the base.
    fn prefix(&self) -> u64 {
        todo!("red: state sync")
    }

    /// Adds a returned batch, merged with any range it overlaps or touches.
    fn add(&mut self, start: u64, end: u64, bytes: usize) {
        todo!("red: state sync")
    }
}

/// One peer behind the fetch window.
pub(crate) struct Window<E, S> {
    context: E,
    peer: Arc<S>,
    returned: Mutex<Returned>,
    prefix: watch::Sender<u64>,
    failures: AtomicU32,
}

impl<E: Clock, S> Window<E, S>
where
    S: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
{
    /// A window over `peer` for a sync whose range starts at `start`.
    pub(crate) fn new(context: E, peer: Arc<S>, start: u64) -> Self {
        todo!("red: state sync")
    }

    /// The most operations and bytes held past the prefix so far.
    pub(crate) fn peak(&self) -> (u64, usize) {
        todo!("red: state sync")
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Returned> {
        todo!("red: state sync")
    }

    /// Asks the peer, within the per-request timeout; a failure spends one of the peer's
    /// retries, and past them the peer is dropped.
    pub(crate) async fn fetch(
        &self,
        request: Request<Family>,
    ) -> Result<Response<Family, Op, Digest>, Reject> {
        todo!("red: state sync")
    }

    /// Notes an operations request: the engine's tip is at or below it.
    fn requested(&self, request: &Request<Family>) {
        todo!("red: state sync")
    }

    /// Records a batch the engine now holds and moves the contiguous prefix.
    fn record(&self, start: u64, response: &Response<Family, Op, Digest>) {
        todo!("red: state sync")
    }
}

/// A response over the Limits table's per-response bound is the peer's fault.
fn checked(response: Response<Family, Op, Digest>) -> Result<Response<Family, Op, Digest>, Reject> {
        todo!("red: state sync")
    }

/// Why the window ends a request: the peer is to be dropped.
#[derive(Debug)]
pub(crate) struct Dropped(pub(crate) Reject);

impl core::fmt::Display for Dropped {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        todo!("red: state sync")
    }
}

impl std::error::Error for Dropped {}

impl<E, S> Source for Window<E, S>
where
    E: Clock + Send + Sync,
    S: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
{
    type Family = Family;
    type Digest = Digest;
    type Op = Op;
    type Error = Dropped;

    async fn serve(&self, request: Request<Family>) -> source::Result<Self> {
        todo!("red: state sync")
    }
}
