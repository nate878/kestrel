//! The proof request and reply frames (wallet-trust, Proof request and reply; B1): what a
//! wallet sends a node and what it gets back. Both sides use this module: the node decodes
//! requests at ingress (storage spec P2) and encodes replies; the wallet encodes requests and
//! matches each reply to the request it answers ([`Outstanding`]).

mod outstanding;
mod reply;
mod request;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod vectors;

pub use commonware_cryptography::sha256::Digest;
pub use outstanding::{AnchorRef, Answer, Outstanding, Received, Reject};
pub use reply::{Bundle, Reply, Status};
pub use request::{Kind, Query, Request, RequestError};

/// Both frames' version byte.
pub const VERSION: u8 = 0x01;
/// A request frame's bound; a node drops a larger frame before decoding it (storage P2).
pub const REQUEST_MAX: usize = 128;
/// The largest committee (consensus spec: n = 3f + 1 ≤ 127).
pub const COMMITTEE_MAX: usize = 127;
/// A committee record of [`COMMITTEE_MAX`] members (wallet-trust, Committee record).
pub const COMMITTEE_RECORD_MAX: usize = 19 + 1_354 * COMMITTEE_MAX;
/// `Finalization::max_encode_size` for [`COMMITTEE_MAX`] members: a 130-byte proposal and
/// Patch 2's `max_certificate_size(n)` = 8 + ⌈n/8⌉ + 5 + 2,484 × n (`kestrel-consensus`).
pub const FINALIZATION_MAX: usize = 130 + 8 + COMMITTEE_MAX.div_ceil(8) + 5 + 2_484 * COMMITTEE_MAX;
/// The largest proof a reply carries: a state proof (72 + 16,384 bytes); a receipt proof is
/// at most 8,192.
pub const PROOF_MAX: usize = crate::proof::HEAD_BYTES + crate::proof::BODY_MAX;
/// The largest reply any request can get: status, the largest proof, and a bundle with a
/// terminal anchor's committee record and the largest finalization.
pub const REPLY_LARGEST: usize = 6
    + 4
    + PROOF_MAX
    + 1
    + 2
    + kestrel_execution::store::HEADER_MAX
    + 1
    + 4
    + COMMITTEE_RECORD_MAX
    + FINALIZATION_MAX;
/// One fixed reply bound, [`REPLY_LARGEST`] rounded up to 512 KiB (owner, 2026-12-12). The
/// wallet checks it on the whole frame before decoding anything.
pub const REPLY_MAX: usize = 524_288;

const _: () = assert!(REPLY_LARGEST <= REPLY_MAX);
