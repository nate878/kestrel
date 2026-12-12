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
        let base = self.base.unwrap_or(self.start);
        match self.ranges.range(..=base).next_back() {
            Some((_, &(end, _))) if end > base => end,
            _ => base,
        }
    }

    /// Adds a returned batch, merged with any range it overlaps or touches.
    fn add(&mut self, start: u64, end: u64, bytes: usize) {
        let (mut first, mut last, mut total) = (start, end, bytes);
        let touching: Vec<u64> = self
            .ranges
            .range(..=end)
            .rev()
            .take_while(|(_, (e, _))| *e >= start)
            .map(|(&s, _)| s)
            .collect();
        for key in touching {
            if let Some((e, b)) = self.ranges.remove(&key) {
                first = first.min(key);
                last = last.max(e);
                total = total.saturating_add(b);
            }
        }
        self.ranges.insert(first, (last, total));
        let prefix = self.prefix();
        let (ops, bytes) = self
            .ranges
            .range(prefix.saturating_add(1)..)
            .fold((0u64, 0usize), |(o, b), (s, (e, n))| (o + (e - s), b + n));
        self.peak_ops = self.peak_ops.max(ops);
        self.peak_bytes = self.peak_bytes.max(bytes);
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
        let (prefix, _) = watch::channel(start);
        Self {
            context,
            peer,
            returned: Mutex::new(Returned {
                start,
                base: None,
                ranges: BTreeMap::new(),
                peak_ops: 0,
                peak_bytes: 0,
            }),
            prefix,
            failures: AtomicU32::new(0),
        }
    }

    /// The most operations and bytes held past the prefix so far.
    pub(crate) fn peak(&self) -> (u64, usize) {
        let returned = self.lock();
        (returned.peak_ops, returned.peak_bytes)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Returned> {
        // A poisoned lock means a panic elsewhere already stops the process (spawned tasks).
        self.returned.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Asks the peer, within the per-request timeout; a failure spends one of the peer's
    /// retries, and past them the peer is dropped.
    pub(crate) async fn fetch(
        &self,
        request: Request<Family>,
    ) -> Result<Response<Family, Op, Digest>, Reject> {
        loop {
            let peer = self.peer.clone();
            let served = self
                .context
                .timeout(REQUEST_TIMEOUT, async move { peer.serve(request).await })
                .await;
            let why = match served {
                // The peer's own feedback is dropped: one invalid response ends the attempt.
                Ok(Ok((response, _))) => return checked(response),
                Ok(Err(e)) => format!("the peer failed a request: {e}"),
                Err(_) => "the peer timed out".to_string(),
            };
            if self.failures.fetch_add(1, Ordering::Relaxed) >= RETRIES_PER_PEER {
                return Err(Reject::Source(why));
            }
        }
    }

    /// Notes an operations request: the engine's tip is at or below it.
    fn requested(&self, request: &Request<Family>) {
        if let Request::Operations { start, .. } = request {
            let mut returned = self.lock();
            returned.base = Some(returned.base.map_or(**start, |b| b.min(**start)));
            let prefix = returned.prefix();
            drop(returned);
            self.prefix.send_replace(prefix);
        }
    }

    /// Records a batch the engine now holds and moves the contiguous prefix.
    fn record(&self, start: u64, response: &Response<Family, Op, Digest>) {
        let (len, bytes) = match response {
            Response::Operations { operations, .. } => (
                operations.len() as u64,
                operations.iter().map(|op| op.encode_size()).sum(),
            ),
            Response::Boundary { op, .. } => (1, op.encode_size()),
        };
        let mut returned = self.lock();
        returned.add(start, start.saturating_add(len), bytes);
        let prefix = returned.prefix();
        drop(returned);
        self.prefix.send_replace(prefix);
    }
}

/// A response over the Limits table's per-response bound is the peer's fault.
fn checked(response: Response<Family, Op, Digest>) -> Result<Response<Family, Op, Digest>, Reject> {
    let max = source::max_response_size::<Family, Digest>(FETCH_BATCH as usize, OP_MAX);
    if response.encode_size() > max {
        return Err(Reject::Response("over the per-response bound"));
    }
    Ok(response)
}

/// Why the window ends a request: the peer is to be dropped.
#[derive(Debug)]
pub(crate) struct Dropped(pub(crate) Reject);

impl core::fmt::Display for Dropped {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:?}", self.0)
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
        let start = *request.start();
        self.requested(&request);
        let mut prefix = self.prefix.subscribe();
        // Held until the prefix is within the window. The engine's request at its own tip is
        // never held, so the prefix keeps moving (Y1.3).
        while start > prefix.borrow_and_update().saturating_add(WINDOW) {
            if prefix.changed().await.is_err() {
                return Err(Dropped(Reject::Source("the window closed".into())));
            }
        }
        let response = self.fetch(request).await.map_err(Dropped)?;
        self.record(start, &response);
        Ok((response, None))
    }
}
