//! A block's consensus context (protocol spec, Block; P1). The block carries Commonware's
//! encoding of the `simplex::Context` it was proposed under, which `kestrel-protocol` keeps as
//! opaque bytes of at most 1,536. It is decoded here with Commonware's codec, and is canonical
//! only if it re-encodes to exactly those bytes; otherwise the block is malformed.

use commonware_codec::{Copying, DecodeExt, Encode, Error as CodecError};
use commonware_consensus::simplex::types::Context;
use commonware_consensus::types::Epoch;
use commonware_cryptography::Digest;
use commonware_cryptography::sha256::Digest as Sha256Digest;

use crate::finalization::CodedCommitment;
use crate::key::ValidatorKey;
use crate::leader::Schedule;

#[derive(Debug)]
pub enum ContextError {
    /// Commonware's codec refused the bytes, trailing bytes included.
    Decode(CodecError),
    /// The bytes decode, but Commonware's encoding of the result differs from them.
    NotCanonical,
}

/// Decodes a block's context bytes as a Simplex context whose parent is named by a `D`, the
/// block type's coding commitment.
pub fn canonical_context<D: Digest>(
    bytes: &[u8],
) -> Result<Context<D, ValidatorKey>, ContextError> {
    let context =
        Context::<D, ValidatorKey>::decode(Copying(bytes)).map_err(ContextError::Decode)?;
    if context.encode().as_ref() != bytes {
        return Err(ContextError::NotCanonical);
    }
    Ok(context)
}

/// Why a block's context fails BV1's context items (execution spec).
#[derive(Debug)]
pub enum ContextReject {
    /// The bytes are not one canonical context (protocol P1).
    Context(ContextError),
    /// The round is not in the block's epoch.
    Epoch,
    /// The context's leader is not the pinned elector's leader for its round.
    Leader,
    /// The parent commitment does not name the header's parent.
    Parent,
}

/// BV1's context items: `bytes` are a canonical context whose round is in `epoch`, whose leader
/// is `schedule`'s leader for that round (so a member), and whose parent commitment names
/// `parent`, the header's parent digest. Returns the leader.
pub fn check<'a>(
    bytes: &[u8],
    epoch: u64,
    parent: &Sha256Digest,
    schedule: &'a Schedule,
) -> Result<&'a ValidatorKey, ContextReject> {
    let context = canonical_context::<CodedCommitment>(bytes).map_err(ContextReject::Context)?;
    if context.round.epoch() != Epoch::new(epoch) {
        return Err(ContextReject::Epoch);
    }
    let leader = schedule
        .leader(context.round)
        .ok_or(ContextReject::Leader)?;
    if context.leader != *leader {
        return Err(ContextReject::Leader);
    }
    if context.parent.1.block() != *parent {
        return Err(ContextReject::Parent);
    }
    Ok(leader)
}
