//! Y1.3: the sync source in front of the offer's source. It holds a request that starts more
//! than [`WINDOW`] operations past the contiguous prefix already returned to CW's engine until
//! that prefix catches up, so answers to far-ahead requests (or short batches) cannot grow the
//! fetched-but-unapplied buffer past the Limits table's caps. It refuses a response of the wrong
//! kind, longer than asked or over its bound through the source's CW feedback, and takes the
//! next one; the engine's own verdicts go back through the same feedback. Timeouts, retries and
//! the choice of peer are the node's resolver's (decision 0053, D-1).

use super::Family;
use super::sync::{FETCH_BATCH, OP_MAX, Op, Reject, WINDOW};
use commonware_codec::EncodeSize as _;
use commonware_cryptography::sha256::Digest;
use commonware_storage::qmdb::sync::{Feedback, Request, Response, Source, source};
use commonware_utils::channel::watch;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

type Served = Response<Family, Op, Digest>;
/// A response and the feedback that judges it, if the source takes one.
pub(crate) type Candidate = (Served, Option<Feedback<Served>>);

/// What the source has returned to the engine, as merged ranges `start -> (end, bytes)`; the
/// lowest operations request the engine has made; and the boundary request, while it is
/// outstanding. The engine asks for the next gap past its journal tip (CW
/// `qmdb/sync/engine.rs:366-417`), so that lowest request is its tip when the sync started or
/// resumed; the contiguous prefix is measured from there. Until the boundary at s arrives the
/// engine applies nothing, so the prefix is then s.
struct Returned {
    start: u64,
    base: Option<u64>,
    boundary: Option<u64>,
    ranges: BTreeMap<u64, (u64, usize)>,
}

impl Returned {
    /// The end of the contiguous run returned from the base, or the boundary's start while it
    /// is outstanding.
    fn prefix(&self) -> u64 {
        let base = self.base.unwrap_or(self.start);
        let returned = match self.ranges.range(..=base).next_back() {
            Some((_, &(end, _))) if end > base => end,
            _ => base,
        };
        self.boundary.map_or(returned, |start| start.min(returned))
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
    }
}

/// The offer's source behind the fetch window.
pub(crate) struct Window<S> {
    peer: Arc<S>,
    returned: Mutex<Returned>,
    prefix: watch::Sender<u64>,
}

impl<S> Window<S>
where
    S: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
{
    /// A window over `peer` for a sync whose range starts at `start`.
    pub(crate) fn new(peer: Arc<S>, start: u64) -> Self {
        let (prefix, _) = watch::channel(start);
        Self {
            peer,
            returned: Mutex::new(Returned {
                start,
                base: None,
                boundary: None,
                ranges: BTreeMap::new(),
            }),
            prefix,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Returned> {
        // A poisoned lock means a panic elsewhere already stops the process (spawned tasks).
        self.returned.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Asks the source; a response the window refuses is rejected through its feedback and
    /// the next one taken. A source with no feedback, or no other answer, ends the attempt.
    pub(crate) async fn fetch(&self, request: Request<Family>) -> Result<Candidate, Reject> {
        let (mut response, mut feedback) = self
            .peer
            .serve(request)
            .await
            .map_err(|e| Reject::Source(format!("the source failed a request: {e}")))?;
        loop {
            match checked(&request, &response) {
                Ok(()) => return Ok((response, feedback)),
                Err(reject) => match next(feedback.take()).await {
                    Some((candidate, judged)) => (response, feedback) = (candidate, Some(judged)),
                    None => return Err(reject),
                },
            }
        }
    }

    /// Notes a request: the engine's tip is at or below an operations request, and nothing is
    /// applied while the boundary request is outstanding.
    fn requested(&self, request: &Request<Family>) {
        let mut returned = self.lock();
        match request {
            Request::Operations { start, .. } => {
                returned.base = Some(returned.base.map_or(**start, |b| b.min(**start)));
            }
            Request::Boundary { start, .. } => returned.boundary = Some(**start),
        }
        let prefix = returned.prefix();
        drop(returned);
        self.prefix.send_replace(prefix);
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
        if matches!(response, Response::Boundary { .. }) {
            returned.boundary = None;
        }
        returned.add(start, start.saturating_add(len), bytes);
        let prefix = returned.prefix();
        drop(returned);
        self.prefix.send_replace(prefix);
    }
}

/// Rejects a response through its feedback and waits for the source's next answer; `None`
/// without feedback, or once the source has no other.
pub(crate) async fn next(feedback: Option<Feedback<Served>>) -> Option<(Served, Feedback<Served>)> {
    match feedback {
        Some(feedback) => feedback.reject().await,
        None => None,
    }
}

/// A response of the wrong kind, longer than asked or over the Limits table's per-response
/// bound is the peer's fault, and refused before it counts toward the prefix. CW's engine
/// verifies the rest.
fn checked(request: &Request<Family>, response: &Served) -> Result<(), Reject> {
    match (request, response) {
        (Request::Operations { max_ops, .. }, Response::Operations { operations, .. }) => {
            if operations.len() as u64 > max_ops.get() {
                return Err(Reject::Response("more operations than asked"));
            }
        }
        (Request::Boundary { .. }, Response::Boundary { .. }) => {}
        _ => return Err(Reject::Response("the wrong kind of response")),
    }
    let max = source::max_response_size::<Family, Digest>(FETCH_BATCH as usize, OP_MAX);
    if response.encode_size() > max {
        return Err(Reject::Response("over the per-response bound"));
    }
    Ok(())
}

/// Why the window ends a request: the attempt ends with the offer refused.
#[derive(Debug)]
pub(crate) struct Dropped(pub(crate) Reject);

impl core::fmt::Display for Dropped {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl std::error::Error for Dropped {}

impl<S> Source for Window<S>
where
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
        let (response, feedback) = self.fetch(request).await.map_err(Dropped)?;
        self.record(start, &response);
        // The engine's verdict, and any later answer it asks for, go through the source's own
        // feedback: the source checks every later answer's kind and length itself.
        Ok((response, feedback))
    }
}
