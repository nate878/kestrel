//! The proof frames on the node's side (wallet-trust, Proof request and reply; storage P2):
//! a request frame is bounded, rate-limited and decoded at ingress, and the reply frame is
//! assembled from the job's answer, with the anchor bundle unless the request named it.

use super::{Ingress, Reply};
use commonware_runtime::{Clock, Supervisor};
use commonware_utils::channel::oneshot;
use kestrel_consensus::finalization::finalized_block;
use kestrel_protocol::header::Header;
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
        (&mut self.answer).await.ok()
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
        if !self.admit_frame(bytes.len()) {
            return Received::Dropped;
        }
        let request = match frame::Request::decode(bytes) {
            Ok(request) => request,
            Err(frame::RequestError::Dropped) => return Received::Dropped,
            Err(frame::RequestError::Invalid { id }) => {
                return self.answer(id, Status::Invalid, Kind::State);
            }
        };
        match self.admit(request.query.clone(), b) {
            Ok(answer) => Received::Queued(Pending { request, answer }),
            Err(reply) => self.answer(request.id, status(reply), request.query.kind()),
        }
    }

    /// An answer sent at once, before any lookup.
    fn answer(&self, id: u32, status: Status, kind: Kind) -> Received {
        match self.encode(frame::Reply { id, status }, kind) {
            Some(bytes) => Received::Answer(bytes),
            None => Received::Dropped,
        }
    }

    /// The frame answering `pending` with its job's `reply`. The bundle is left out only when
    /// the request named the anchor this proof uses; otherwise `certified` gives its
    /// finalization and committee record, which must be present exactly for a terminal
    /// anchor. With no finalization for the anchor (`None`), the answer is `busy` (storage Y6).
    /// `None` sends nothing: a reply over its bound, a finalization that names another block,
    /// or a committee record that does not match the anchor, disables proof serving like a
    /// failed self-check (P5).
    pub async fn reply_frame(
        &self,
        pending: Pending,
        reply: Reply,
        certified: impl AsyncFnOnce(&Header) -> Option<Certified>,
    ) -> Option<Vec<u8>> {
        let request = pending.request;
        let (id, kind) = (request.id, request.query.kind());
        let status = match reply {
            Reply::Proof { anchor, proof } => {
                let header = match Header::decode(&anchor) {
                    Ok(header) => header,
                    Err(e) => return self.refuse(format!("decode the anchor header: {e:?}")),
                };
                let bundle = if request.named_anchor() == Some(&header.digest) {
                    None
                } else {
                    let Some(Certified {
                        finalization,
                        committee,
                    }) = certified(&header).await
                    else {
                        let status = Status::Busy;
                        return self.encode(frame::Reply { id, status }, kind);
                    };
                    if finalized_block(&finalization) != Some(header.digest) {
                        return self.refuse(format!(
                            "the finalization sent with the anchor at height {} does not name it",
                            header.height
                        ));
                    }
                    if committee.is_some() != terminal(&header) {
                        return self.refuse(format!(
                            "the anchor at height {} is {}a terminal header, and its bundle {} \
                             a committee record",
                            header.height,
                            if terminal(&header) { "" } else { "not " },
                            if committee.is_some() { "has" } else { "lacks" },
                        ));
                    }
                    Some(Bundle {
                        header: anchor,
                        committee,
                        finalization,
                    })
                };
                Status::Proof { proof, bundle }
            }
            other => status(other),
        };
        let bytes = self.encode(frame::Reply { id, status }, kind)?;
        // Checked again just before sending, without a lock (P5): another job may have
        // disabled serving while this reply was assembled.
        if self.disabled.load(Ordering::Acquire) {
            let status = Status::Busy;
            return self.encode(frame::Reply { id, status }, kind);
        }
        Some(bytes)
    }

    /// P5's flag, checked once more just before a reply leaves the node, since it may wait for
    /// its client's quota after `reply_frame`: once proof serving is disabled, any reply
    /// becomes `busy` with its own `id`. `None` sends nothing (no `id` to answer).
    pub fn last_check(&self, reply: Vec<u8>) -> Option<Vec<u8>> {
        if !self.disabled.load(Ordering::Acquire) {
            return Some(reply);
        }
        let id = frame::Reply::id(&reply)?;
        let status = Status::Busy;
        self.encode(frame::Reply { id, status }, Kind::State)
    }

    /// The reply's bytes, refused if it is over a bound of B1.
    fn encode(&self, reply: frame::Reply, kind: Kind) -> Option<Vec<u8>> {
        match reply.encode(kind) {
            Ok(bytes) => Some(bytes),
            Err(e) => self.refuse(format!("encode a reply frame: {e}")),
        }
    }

    /// A reply that cannot be sent as built: nothing is sent, and proof serving is disabled
    /// with an alarm; the node keeps validating (P5).
    fn refuse(&self, why: String) -> Option<Vec<u8>> {
        self.disabled.store(true, Ordering::Release);
        error!(
            %why,
            "ALARM: a proof reply failed the node's own check; proof serving is disabled on \
             this node until it restarts, and it keeps validating"
        );
        None
    }
}

/// Whether `header` is a terminal header, whose bundle carries the committee record it hands
/// over to (E3): it commits to a next committee, and is not genesis, which the wallet pins.
pub(super) fn terminal(header: &Header) -> bool {
    header.height > 0 && header.next_committee.0 != [0; 32]
}

fn status(reply: Reply) -> Status {
    match reply {
        Reply::Invalid => Status::Invalid,
        Reply::Expired => Status::Expired,
        Reply::Busy | Reply::Proof { .. } => Status::Busy,
    }
}
