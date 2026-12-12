//! The proof frames on the node's side (wallet-trust, Proof request and reply; storage P2):
//! a request frame is bounded, rate-limited and decoded at ingress, and the reply frame is
//! assembled from the job's answer, with the anchor bundle unless the request named it.

use super::{Ingress, Reply};
use commonware_runtime::{Clock, Supervisor};
use commonware_utils::channel::oneshot;
use kestrel_execution::store::Header;
use kestrel_wallet::frame::{self, Bundle, Kind, Status};
use std::sync::atomic::Ordering;
use tracing::error;

/// What ingress does with a received frame.
#[derive(Debug)]
pub enum Received {
    /// Nothing is sent: over the frame bound or the aggregate rate, or with no `id` to answer
    /// (shorter than 5 bytes, or another version).
    Dropped,
    /// The answer to send now, before any lookup: `invalid`, `expired` or `busy`.
    Answer(Vec<u8>),
    /// Queued as a job; [`Ingress::reply_frame`] turns its answer into the frame to send.
    Queued(Pending),
}

/// A queued request, waiting for its job's answer.
#[derive(Debug)]
pub struct Pending {
    request: frame::Request,
    answer: oneshot::Receiver<Reply>,
}

impl Pending {
    /// The job's answer, for [`Ingress::reply_frame`]; `None` when nothing is to be sent
    /// (the proof failed the node's own check, P5) or the builders stopped.
    pub async fn answer(&mut self) -> Option<Reply> {
        todo!("red: proof frames")
    }
}

/// The anchor's finalization and, for a terminal header, the committee record it hands over
/// to (E3). The node's consensus side holds both for its published tip (RT3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certified {
    pub finalization: Vec<u8>,
    pub committee: Option<Vec<u8>>,
}

impl<E: Clock + Supervisor> Ingress<E> {
    /// P2 on a frame: the bound and aggregate rate, exact decoding, then [`Ingress::admit`].
    pub fn receive(&self, bytes: &[u8], b: u64) -> Received {
        todo!("red: proof frames")
    }

    /// An answer sent at once, before any lookup.
    fn answer(&self, id: u32, status: Status, kind: Kind) -> Received {
        todo!("red: proof frames")
    }

    /// The frame answering `pending` with its job's `reply`. The bundle is left out only when
    /// the request named the anchor this proof uses; otherwise `certified` gives its
    /// finalization and committee record. `None` sends nothing: a reply over its bound
    /// disables proof serving like a failed self-check (P5).
    pub fn reply_frame(
        &self,
        pending: Pending,
        reply: Reply,
        certified: impl FnOnce(&Header) -> Certified,
    ) -> Option<Vec<u8>> {
        todo!("red: proof frames")
    }

    /// The reply's bytes, refused if it is over a bound of B1.
    fn encode(&self, reply: frame::Reply, kind: Kind) -> Option<Vec<u8>> {
        todo!("red: proof frames")
    }

    /// A reply that cannot be sent as built: nothing is sent, and proof serving is disabled
    /// with an alarm; the node keeps validating (P5).
    fn refuse(&self, why: String) -> Option<Vec<u8>> {
        todo!("red: proof frames")
    }
}

fn status(reply: Reply) -> Status {
        todo!("red: proof frames")
    }
