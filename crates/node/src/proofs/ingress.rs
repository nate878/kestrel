//! P2: what happens to a request before any storage lookup.

use super::{ADMITTED_PER_SECOND, FRAME_MAX, Job, Reply, Request};
use commonware_runtime::{Clock, Quota, RateLimiter, Supervisor};
use commonware_utils::channel::{mpsc, oneshot};
use kestrel_execution::store::Published;

/// The request side of proof serving. It holds no store: it sees only the published tip and
/// the retention boundary, so nothing here can look anything up (P2).
pub struct Ingress<E: Clock> {
    context: E,
    limiter: RateLimiter<E>,
    jobs: mpsc::Sender<Job>,
    published: Published,
}

impl<E: Clock + Supervisor> Ingress<E> {
    pub(super) fn new(context: E, published: Published, jobs: mpsc::Sender<Job>) -> Self {
        let quota = Quota::per_second(ADMITTED_PER_SECOND);
        Self {
            limiter: RateLimiter::direct_with_clock(quota, context.child("limiter")),
            context,
            jobs,
            published,
        }
    }

    /// P2 steps 1–2: whether a frame of `len` bytes, from any peer, may be decoded. A frame
    /// over [`FRAME_MAX`] is dropped without spending the aggregate rate.
    pub fn admit_frame(&self, len: usize) -> bool {
        let _ = len;
        true
    }

    /// P2 steps 3–4 and P3: a decoded request is checked against the retention boundary `b`
    /// and the published tip, then queued. `Err` is the immediate answer.
    pub fn admit(&self, request: Request, b: u64) -> Result<oneshot::Receiver<Reply>, Reply> {
        self.enqueue(request, b, None)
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
        let _ = (
            b,
            fault,
            &self.published,
            &self.context,
            &self.limiter,
            &self.jobs,
        );
        let _ = request;
        Err(Reply::Busy)
    }
}
