//! The request frame: `version ‖ id u32 ‖ held [32] ‖ kind u8 ‖ account [32]` (70 bytes) or
//! `‖ height u64 ‖ index u32` (50 bytes). Exact: any other length is malformed.

use super::VERSION;
use commonware_cryptography::sha256::Digest;
use kestrel_execution::state::Key;

const STATE: u8 = 0;
const RECEIPT: u8 = 1;
const STATE_LEN: usize = 70;
const RECEIPT_LEN: usize = 50;
/// Offset of the kind byte, after `version ‖ id ‖ held`.
const KIND_AT: usize = 1 + 4 + 32;

/// What is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Query {
    /// A state proof for `account` at the node's published tip (S1).
    State { account: Key },
    /// A receipt proof for receipt `index` of the block at `height` (H1).
    Receipt { height: u64, index: u32 },
}

/// The kind of proof a query asks for, which bounds the reply's proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    State,
    Receipt,
}

impl Query {
    pub fn kind(&self) -> Kind {
        match self {
            Self::State { .. } => Kind::State,
            Self::Receipt { .. } => Kind::Receipt,
        }
    }
}

/// One request: the wallet's `id` for it, the anchor it asks the node not to resend (all
/// zeros for none), and the query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: u32,
    pub held: Digest,
    pub query: Query,
}

/// Why a request frame is not queued (storage P2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestError {
    /// Shorter than 5 bytes, or another version: there is no `id` to answer, so it is
    /// dropped unanswered.
    Dropped,
    /// Malformed, with an `id` to answer `invalid` to.
    Invalid { id: u32 },
}

impl Request {
    /// The anchor the request names, if any: all zeros names none.
    pub fn named_anchor(&self) -> Option<&Digest> {
        (self.held.0 != [0; 32]).then_some(&self.held)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(STATE_LEN);
        out.push(VERSION);
        out.extend_from_slice(&self.id.to_be_bytes());
        out.extend_from_slice(&self.held.0);
        match &self.query {
            Query::State { account } => {
                out.push(STATE);
                out.extend_from_slice(account.as_ref());
            }
            Query::Receipt { height, index } => {
                out.push(RECEIPT);
                out.extend_from_slice(&height.to_be_bytes());
                out.extend_from_slice(&index.to_be_bytes());
            }
        }
        out
    }

    /// Exact decoding. Reads only fixed offsets of a frame whose length was already checked.
    pub fn decode(frame: &[u8]) -> Result<Self, RequestError> {
        let (Some(&version), Some(id)) = (frame.first(), frame.get(1..5)) else {
            return Err(RequestError::Dropped);
        };
        if version != VERSION {
            return Err(RequestError::Dropped);
        }
        let id = u32::from_be_bytes(id.try_into().map_err(|_| RequestError::Dropped)?);
        let invalid = RequestError::Invalid { id };
        let field = |range: core::ops::Range<usize>| frame.get(range).ok_or(invalid);
        let held: [u8; 32] = field(5..KIND_AT)?.try_into().map_err(|_| invalid)?;
        let query = match (frame.len(), frame.get(KIND_AT)) {
            (STATE_LEN, Some(&STATE)) => {
                let account: [u8; 32] = field(KIND_AT + 1..STATE_LEN)?
                    .try_into()
                    .map_err(|_| invalid)?;
                Query::State {
                    account: Key::new(account),
                }
            }
            (RECEIPT_LEN, Some(&RECEIPT)) => {
                let height = field(KIND_AT + 1..KIND_AT + 9)?;
                let index = field(KIND_AT + 9..RECEIPT_LEN)?;
                Query::Receipt {
                    height: u64::from_be_bytes(height.try_into().map_err(|_| invalid)?),
                    index: u32::from_be_bytes(index.try_into().map_err(|_| invalid)?),
                }
            }
            _ => return Err(invalid),
        };
        Ok(Self {
            id,
            held: Digest::from(held),
            query,
        })
    }
}
