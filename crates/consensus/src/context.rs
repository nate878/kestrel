//! A block's consensus context (protocol spec, Block; P1). The block carries Commonware's
//! encoding of the `simplex::Context` it was proposed under, which `kestrel-protocol` keeps as
//! opaque bytes of at most 1,536. It is decoded here with Commonware's codec, and is canonical
//! only if it re-encodes to exactly those bytes; otherwise the block is malformed.

use commonware_codec::{Copying, DecodeExt, Encode, Error as CodecError, Read};

#[derive(Debug)]
pub enum ContextError {
    /// Commonware's codec refused the bytes, trailing bytes included.
    Decode(CodecError),
    /// The bytes decode, but Commonware's encoding of the result differs from them.
    NotCanonical,
}

/// Decodes a block's context bytes as `C`, the block type's `simplex::Context`.
pub fn canonical_context<C: Read<Cfg = ()> + Encode>(bytes: &[u8]) -> Result<C, ContextError> {
    let context = C::decode(Copying(bytes)).map_err(ContextError::Decode)?;
    if context.encode().as_ref() != bytes {
        return Err(ContextError::NotCanonical);
    }
    Ok(context)
}
