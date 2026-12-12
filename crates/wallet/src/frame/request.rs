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
        todo!("red: proof frames")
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
        todo!("red: proof frames")
    }

    pub fn encode(&self) -> Vec<u8> {
        todo!("red: proof frames")
    }

    /// Exact decoding. Reads only fixed offsets of a frame whose length was already checked.
    pub fn decode(frame: &[u8]) -> Result<Self, RequestError> {
        todo!("red: proof frames")
    }
}
