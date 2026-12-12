//! The reply frame: `version ‖ id u32 ‖ status u8`, and for a proof `proof_len u32 ‖ proof ‖
//! bundle u8 ‖ [header_len u16 ‖ header ‖ committee u8 ‖ [committee_len u32 ‖ record] ‖
//! finalization to the end]`. Every length is checked against its bound before its bytes are
//! read, and the whole frame against [`REPLY_MAX`] before anything is.

use super::{COMMITTEE_RECORD_MAX, FINALIZATION_MAX, Kind, PROOF_MAX, REPLY_MAX, VERSION};
use crate::proof::{Error, RECEIPT_PROOF_MAX, Reader, bounded};
use kestrel_execution::store::{HEADER_MAX, HEADER_PREFIX};

const PROOF: u8 = 0;
const INVALID: u8 = 1;
const EXPIRED: u8 = 2;
const BUSY: u8 = 3;

/// The anchor a proof rests on: its header, the committee record it hands over to when it is
/// a terminal header (E3), and its finalization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    pub header: Vec<u8>,
    pub committee: Option<Vec<u8>>,
    pub finalization: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// The proof's bytes, and its anchor's bundle unless the request named that anchor.
    Proof {
        proof: Vec<u8>,
        bundle: Option<Bundle>,
    },
    Invalid,
    Expired,
    Busy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub id: u32,
    pub status: Status,
}

/// A proof's bound for the kind of request it answers.
fn proof_max(kind: Kind) -> usize {
        todo!("red: proof frames")
    }

impl Reply {
    /// The `id` of a reply frame within [`REPLY_MAX`], read before anything else, so the
    /// wallet can find the request it answers.
    pub fn id(frame: &[u8]) -> Option<u32> {
        todo!("red: proof frames")
    }

    /// The encoding, refused if [`Reply::decode`] would refuse it for a request of `kind`.
    pub fn encode(&self, kind: Kind) -> Result<Vec<u8>, Error> {
        todo!("red: proof frames")
    }

    /// Exact decoding of a reply to a request of `kind`.
    pub fn decode(frame: &[u8], kind: Kind) -> Result<Self, Error> {
        todo!("red: proof frames")
    }
}

fn check_header(len: usize) -> Result<usize, Error> {
        todo!("red: proof frames")
    }

fn encode_bundle(out: &mut Vec<u8>, bundle: &Bundle) -> Result<(), Error> {
        todo!("red: proof frames")
    }

fn decode_bundle(r: &mut Reader<'_>) -> Result<Bundle, Error> {
        todo!("red: proof frames")
    }
