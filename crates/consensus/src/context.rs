//! A block's consensus context (protocol spec, Block; P1). The block carries Commonware's
//! encoding of the `simplex::Context` it was proposed under, which `kestrel-protocol` keeps as
//! opaque bytes of at most 1,536. It is decoded here with Commonware's codec, and is canonical
//! only if it re-encodes to exactly those bytes; otherwise the block is malformed.

use commonware_codec::{Copying, DecodeExt, Encode, Error as CodecError};
use commonware_consensus::simplex::types::Context;
use commonware_cryptography::Digest;

use crate::key::ValidatorKey;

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
