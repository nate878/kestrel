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
    match kind {
        Kind::State => PROOF_MAX,
        Kind::Receipt => RECEIPT_PROOF_MAX,
    }
}

impl Reply {
    /// The `id` of a reply frame within [`REPLY_MAX`], read before anything else, so the
    /// wallet can find the request it answers.
    pub fn id(frame: &[u8]) -> Option<u32> {
        if frame.len() > REPLY_MAX || frame.first() != Some(&VERSION) {
            return None;
        }
        Some(u32::from_be_bytes(frame.get(1..5)?.try_into().ok()?))
    }

    /// The encoding, refused if [`Reply::decode`] would refuse it for a request of `kind`.
    pub fn encode(&self, kind: Kind) -> Result<Vec<u8>, Error> {
        let mut out = vec![VERSION];
        out.extend_from_slice(&self.id.to_be_bytes());
        match &self.status {
            Status::Invalid => out.push(INVALID),
            Status::Expired => out.push(EXPIRED),
            Status::Busy => out.push(BUSY),
            Status::Proof { proof, bundle } => {
                out.push(PROOF);
                let len = bounded(proof.len(), proof_max(kind), "proof")?;
                out.extend_from_slice(&(len as u32).to_be_bytes());
                out.extend_from_slice(proof);
                match bundle {
                    None => out.push(0),
                    Some(bundle) => {
                        out.push(1);
                        encode_bundle(&mut out, bundle)?;
                    }
                }
            }
        }
        bounded(out.len(), REPLY_MAX, "reply")?;
        Ok(out)
    }

    /// Exact decoding of a reply to a request of `kind`.
    pub fn decode(frame: &[u8], kind: Kind) -> Result<Self, Error> {
        bounded(frame.len(), REPLY_MAX, "reply")?;
        let mut r = Reader::new(frame);
        if r.u8("version")? != VERSION {
            return Err(Error::Malformed("reply version"));
        }
        let id = r.u32("id")?;
        let status = match r.u8("status")? {
            INVALID => Status::Invalid,
            EXPIRED => Status::Expired,
            BUSY => Status::Busy,
            PROOF => {
                let len = bounded(r.u32("proof length")? as usize, proof_max(kind), "proof")?;
                let proof = r.take(len, "proof")?.to_vec();
                let bundle = match r.u8("bundle")? {
                    0 => None,
                    1 => Some(decode_bundle(&mut r)?),
                    _ => return Err(Error::Malformed("bundle flag")),
                };
                Status::Proof { proof, bundle }
            }
            _ => return Err(Error::Malformed("status")),
        };
        r.finish()?;
        Ok(Self { id, status })
    }
}

fn check_header(len: usize) -> Result<usize, Error> {
    if len < HEADER_PREFIX {
        return Err(Error::Malformed("anchor header"));
    }
    bounded(len, HEADER_MAX, "anchor header")
}

fn encode_bundle(out: &mut Vec<u8>, bundle: &Bundle) -> Result<(), Error> {
    let len = check_header(bundle.header.len())?;
    out.extend_from_slice(&(len as u16).to_be_bytes());
    out.extend_from_slice(&bundle.header);
    match &bundle.committee {
        None => out.push(0),
        Some(record) => {
            out.push(1);
            let len = bounded(record.len(), COMMITTEE_RECORD_MAX, "committee record")?;
            out.extend_from_slice(&(len as u32).to_be_bytes());
            out.extend_from_slice(record);
        }
    }
    bounded(bundle.finalization.len(), FINALIZATION_MAX, "finalization")?;
    out.extend_from_slice(&bundle.finalization);
    Ok(())
}

fn decode_bundle(r: &mut Reader<'_>) -> Result<Bundle, Error> {
    let len = check_header(r.u16("header length")? as usize)?;
    let header = r.take(len, "anchor header")?.to_vec();
    let committee = match r.u8("committee flag")? {
        0 => None,
        1 => {
            let len = r.u32("committee length")? as usize;
            let len = bounded(len, COMMITTEE_RECORD_MAX, "committee record")?;
            Some(r.take(len, "committee record")?.to_vec())
        }
        _ => return Err(Error::Malformed("committee flag")),
    };
    let finalization = r.rest();
    bounded(finalization.len(), FINALIZATION_MAX, "finalization")?;
    Ok(Bundle {
        header,
        committee,
        finalization: finalization.to_vec(),
    })
}
