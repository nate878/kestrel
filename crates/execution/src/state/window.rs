//! Y1.3: the sync source in front of the offer's source. It holds a request that starts more
//! than [`WINDOW`] operations past the contiguous prefix already returned to CW's engine until
//! that prefix catches up, so answers to far-ahead requests (or short batches) cannot grow the
//! fetched-but-unapplied buffer past the Limits table's caps. It checks every candidate itself:
//! its kind, length and bound, and its proof against o exactly as CW's engine does
//! (`qmdb/sync/engine.rs:67-102`). A candidate that fails is rejected through the source's CW
//! feedback and the next taken; the one that passes is accepted, recorded, and handed to the
//! engine without feedback, so no candidate reaches the engine unrecorded. Timeouts, retries
//! and the choice of peer are the node's resolver's (decision 0053, D-1).

use super::Family;
use super::sync::{FETCH_BATCH, OP_MAX, Op, Reject, WINDOW};
use commonware_codec::EncodeSize as _;
use commonware_cryptography::sha256::Digest;
use commonware_storage::qmdb::ProofExt as _;
use commonware_storage::qmdb::sync::{Feedback, Request, Response, Source, source};
use commonware_utils::channel::watch;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

type Served = Response<Family, Op, Digest>;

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
    /// o, the offer's ops root, against which every proof is checked.
    ops_root: Digest,
    returned: Mutex<Returned>,
    prefix: watch::Sender<u64>,
}

impl<S> Window<S>
where
    S: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
{
    /// A window over `peer` for a sync whose range starts at `start`.
    pub(crate) fn new(peer: Arc<S>, start: u64, ops_root: Digest) -> Self {
        let (prefix, _) = watch::channel(start);
        Self {
            peer,
            ops_root,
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
    /// Asks the source for the first candidate that passes the window's checks; each that
    /// fails is rejected through its feedback. Without feedback, or with no other answer, the
    /// attempt ends.
    pub(crate) async fn fetch(&self, request: Request<Family>) -> Result<Served, Reject> {
        let (mut response, mut feedback) = self
            .peer
            .serve(request)
            .await
            .map_err(|e| Reject::Source(format!("the source failed a request: {e}")))?;
        loop {
            let reject = match checked(&request, &response) {
                Ok(()) if verified(&request, &self.ops_root, &response) => {
                    if let Some(feedback) = feedback {
                        feedback.accept();
                    }
                    return Ok(response);
                }
                Ok(()) => Reject::Response("the proof does not verify against o"),
                Err(reject) => reject,
            };
            match next(feedback.take()).await {
                Some((candidate, judged)) => (response, feedback) = (candidate, Some(judged)),
                None => return Err(reject),
            }
        }
    }

    /// The contiguous prefix returned to the engine.
    #[cfg(test)]
    pub(crate) fn prefix(&self) -> u64 {
        *self.prefix.borrow()
    }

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

/// CW's own check of a response against the request and o (`qmdb/sync/engine.rs:67-102`).
fn verified(request: &Request<Family>, ops_root: &Digest, response: &Served) -> bool {
    use commonware_cryptography::Sha256;
    if response.proof().leaves != request.size() {
        return false;
    }
    match (request, response) {
        (
            Request::Operations { start, max_ops, .. },
            Response::Operations { proof, operations },
        ) => {
            let len = operations.len() as u64;
            len > 0
                && len <= max_ops.get()
                && proof.verify::<Sha256, _>(*start, operations, ops_root)
        }
        (
            Request::Boundary { start, .. },
            Response::Boundary {
                proof,
                op,
                pinned_nodes,
            },
        ) => proof.verify_with_pinned_nodes::<Sha256, _>(*start, [op], pinned_nodes, ops_root),
        _ => false,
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
        let response = self.fetch(request).await.map_err(Dropped)?;
        self.record(start, &response);
        Ok((response, None))
    }
}
