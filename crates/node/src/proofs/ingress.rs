//! P2: what happens to a request before any storage lookup.

use super::{ADMITTED_PER_SECOND, FRAME_MAX, Job, Reply, Request};
use commonware_runtime::{Clock, Quota, RateLimiter, Supervisor};
use commonware_utils::channel::{mpsc, oneshot};
use kestrel_execution::store::Published;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// The request side of proof serving. It holds no store: it sees only the published tip and
/// the retention boundary, so nothing here can look anything up (P2).
pub struct Ingress<E: Clock> {
    context: E,
    limiter: RateLimiter<E>,
    jobs: mpsc::Sender<Job>,
    published: Published,
    /// Set when a proof fails its own check: every request is then answered `busy` (P5).
    pub(super) disabled: Arc<AtomicBool>,
}

impl<E: Clock + Supervisor> Ingress<E> {
    pub(super) fn new(
        context: E,
        published: Published,
        jobs: mpsc::Sender<Job>,
        disabled: Arc<AtomicBool>,
    ) -> Self {
        let quota = Quota::per_second(ADMITTED_PER_SECOND);
        Self {
            limiter: RateLimiter::direct_with_clock(quota, context.child("limiter")),
            context,
            jobs,
            published,
            disabled,
        }
    }

    /// P2 steps 1–2: whether a frame of `len` bytes, from any peer, may be decoded. A frame
    /// over [`FRAME_MAX`] is dropped without spending the aggregate rate.
    pub fn admit_frame(&self, len: usize) -> bool {
        len <= FRAME_MAX && self.limiter.check().is_ok()
    }

    /// P2 steps 3–4 and P3: a decoded request is checked against the retention boundary `b`
    /// and the published tip, then queued; everything is `busy` once proof serving is disabled
    /// (P5). `Err` is the immediate answer.
    pub fn admit(&self, request: Request, b: u64) -> Result<oneshot::Receiver<Reply>, Reply> {
        self.enqueue(request, b, None)
    }

    /// Whether the queue's receiving side is gone: every builder has ended.
    #[cfg(test)]
    pub(super) fn queue_closed(&self) -> bool {
        self.jobs.is_closed()
    }

    #[cfg(test)]
    pub(super) fn admit_faulty(
        &self,
        request: Request,
        fault: super::service::Fault,
    ) -> Result<oneshot::Receiver<Reply>, Reply> {
        self.enqueue(request, 0, Some(fault))
    }

    fn enqueue(
        &self,
        request: Request,
        b: u64,
        fault: Option<super::service::Fault>,
    ) -> Result<oneshot::Receiver<Reply>, Reply> {
        if self.disabled.load(Ordering::Acquire) {
            return Err(Reply::Busy);
        }
        if let Request::Receipt { height, .. } = request {
            let tip = self.published.tip().header.height;
            if height < b || height > tip {
                return Err(Reply::Expired);
            }
        }
        let (reply, answer) = oneshot::channel();
        let job = Job {
            request,
            admitted: self.context.current(),
            reply,
            fault,
        };
        // A closed queue means the builders stopped and the node is halting.
        match self.jobs.try_send(job) {
            Ok(()) => Ok(answer),
            Err(_) => Err(Reply::Busy),
        }
    }
}
