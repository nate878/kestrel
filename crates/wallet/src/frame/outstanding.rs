//! Matching replies to requests (wallet-trust, Proof request and reply, wallet checks 1–4).
//! A reply is taken only from the peer a request went to, for an `id` still outstanding, and
//! only if its proof answers exactly what was asked.

use super::{Bundle, Query, Reply, Request, Status};
use crate::proof::{Error, ReceiptProof, StateProof};
use commonware_cryptography::sha256::Digest;
use kestrel_execution::store::Header;
use std::collections::{BTreeMap, BTreeSet};

/// The requests one command has outstanding, by peer and `id`. A reply retires its request,
/// so a duplicate or late reply finds nothing and is dropped. An `id` is never reused within
/// the command. Its size is bounded by the command's budget (B2).
pub struct Outstanding<P> {
    pending: BTreeMap<(P, u32), Request>,
    used: BTreeSet<u32>,
}

/// The anchor a proof is verified against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnchorRef {
    /// The bundle was omitted: the anchor the request named. The caller verifies against it
    /// only if it is still its accepted, usable anchor (E4, E6).
    Held(Digest),
    /// The anchor sent with the proof; it goes through E4 before the proof is verified.
    Sent(Bundle),
}

/// What a matched reply says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    State {
        proof: Box<StateProof>,
        anchor: AnchorRef,
    },
    Receipt {
        proof: Box<ReceiptProof>,
        anchor: AnchorRef,
    },
    Invalid,
    Expired,
    Busy,
}

/// Why a matched reply is refused. The wallet ends the attempt with that node (P1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reject {
    /// Not a reply frame, or its proof is not a proof of the kind asked for.
    Malformed(Error),
    /// A state proof for another account.
    OtherAccount,
    /// A receipt proof for another block or receipt index.
    OtherReceipt,
    /// The bundle was omitted, but the request named no anchor.
    UnnamedOmission,
}

/// What became of a received frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Received {
    /// It answers no outstanding request from that peer: over the cap, unreadable, another
    /// peer's, an unknown `id`, a duplicate or late. Its bytes still count against B2.
    Dropped,
    /// The request it answers, now retired, and the checked answer.
    Answered(Request, Result<Answer, Reject>),
}

impl<P: Ord + Clone> Default for Outstanding<P> {
    fn default() -> Self {
        Self {
            pending: BTreeMap::new(),
            used: BTreeSet::new(),
        }
    }
}

impl<P: Ord + Clone> Outstanding<P> {
    /// Records `request` as sent to `peer` and returns its frame; `None` if its `id` was used
    /// before in this command.
    pub fn send(&mut self, peer: P, request: Request) -> Option<Vec<u8>> {
        if !self.used.insert(request.id) {
            return None;
        }
        let frame = request.encode();
        self.pending.insert((peer, request.id), request);
        Some(frame)
    }

    /// Retires a request that timed out; a reply arriving later is dropped.
    pub fn expire(&mut self, peer: &P, id: u32) {
        self.pending.remove(&(peer.clone(), id));
    }

    /// A frame from `peer`. [`Reply::id`] checks its size before anything is read.
    pub fn receive(&mut self, peer: &P, frame: &[u8]) -> Received {
        let Some(id) = Reply::id(frame) else {
            return Received::Dropped;
        };
        let Some(request) = self.pending.remove(&(peer.clone(), id)) else {
            return Received::Dropped;
        };
        let answer = answer(&request, frame);
        Received::Answered(request, answer)
    }
}

/// The reply checked against exactly what `request` asked.
fn answer(request: &Request, frame: &[u8]) -> Result<Answer, Reject> {
    let reply = Reply::decode(frame, request.query.kind()).map_err(Reject::Malformed)?;
    let (proof, bundle) = match reply.status {
        Status::Invalid => return Ok(Answer::Invalid),
        Status::Expired => return Ok(Answer::Expired),
        Status::Busy => return Ok(Answer::Busy),
        Status::Proof { proof, bundle } => (proof, bundle),
    };
    let anchor = match (bundle, request.named_anchor()) {
        (Some(bundle), _) => AnchorRef::Sent(bundle),
        (None, Some(held)) => AnchorRef::Held(*held),
        (None, None) => return Err(Reject::UnnamedOmission),
    };
    match &request.query {
        Query::State { account } => {
            let proof = StateProof::decode(&proof).map_err(Reject::Malformed)?;
            if &proof.account != account {
                return Err(Reject::OtherAccount);
            }
            Ok(Answer::State {
                proof: Box::new(proof),
                anchor,
            })
        }
        Query::Receipt { height, index } => {
            let proof = ReceiptProof::decode(&proof).map_err(Reject::Malformed)?;
            let header = Header::decode(&proof.header)
                .map_err(|_| Reject::Malformed(Error::Malformed("header")))?;
            if header.height != *height || proof.index != *index {
                return Err(Reject::OtherReceipt);
            }
            Ok(Answer::Receipt {
                proof: Box::new(proof),
                anchor,
            })
        }
    }
}
