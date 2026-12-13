//! A finalization's bytes as Kestrel keeps them outside consensus (storage Y5's kind-1 WAL
//! entry, execution AP6): CW's `Finalization` encoding, a proposal and Patch 2's certificate.

use commonware_codec::{Copying, Decode, DecodeExt};
use commonware_consensus::types::coding::{COMMITMENT_DIGEST_SIZE, COMMITMENT_SIZE};
use commonware_consensus::types::{Round, View};
use commonware_cryptography::sha256::Digest;

use crate::certificate::{Certificate, max_certificate_size};
use crate::committee::MAX_ADMITTED;

/// A proposal's largest encoding: its round (epoch and view) and parent view, each a varint of
/// at most 10 bytes, then the coded commitment (CW `marshal::coding`).
pub const PROPOSAL_MAX: usize = 3 * 10 + COMMITMENT_SIZE;

/// A finalization's largest encoding: the largest proposal and a certificate of the largest
/// admitted committee (W1).
pub const FINALIZATION_MAX: usize = PROPOSAL_MAX + max_certificate_size(MAX_ADMITTED as u32);

/// The block a finalization names: the first digest of its proposal's coded commitment (CW
/// `Commitment::block`). `None` unless `bytes` are exactly one finalization of at most
/// [`FINALIZATION_MAX`] bytes, with a well-formed certificate. Its signatures are not checked:
/// whoever passes it on has verified it.
pub fn finalized_block(bytes: &[u8]) -> Option<Digest> {
    if bytes.len() > FINALIZATION_MAX {
        return None;
    }
    type Encoded = (Round, View, [u8; COMMITMENT_SIZE], Certificate);
    let (_, _, payload, _) =
        Encoded::decode_cfg(Copying(bytes), &((), (), (), MAX_ADMITTED)).ok()?;
    Digest::decode(Copying(&payload[..COMMITMENT_DIGEST_SIZE])).ok()
}
