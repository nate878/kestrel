//! The proofs a node serves and the wallet verifies (wallet-trust State proof and Receipt proof;
//! S1, H1, B1). Every decoder checks its B1 bound before reading, reads exactly, and refuses
//! trailing bytes. Each proof's `encode` refuses a proof outside the same bounds, so a node
//! checks a response's size by encoding it (storage spec P3).

#[cfg(test)]
pub(crate) mod fixtures;
mod receipt;
#[cfg(test)]
mod receipt_tests;
mod state;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod vectors;

pub use receipt::{
    Anchor, BMT_MAX_SIBLINGS, MMR_MAX_DIGESTS, RECEIPT_PROOF_MAX, ReceiptProof, Verified,
};
pub use state::{BODY_MAX, Body, HEAD_BYTES, STATE_MAX_DIGESTS, StateProof};

/// The format byte both proofs start with.
pub const FORMAT: u8 = 0x01;

/// Why a proof is refused. None of these is the node's fault to the wallet: it tries the next
/// node (wallet-trust P1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The input, or a length field in it, exceeds its B1 bound. Checked before reading on.
    TooLarge {
        what: &'static str,
        len: usize,
        max: usize,
    },
    /// Not this format's encoding: a wrong format byte, an unknown kind, a short or long
    /// field, trailing bytes, or a part Commonware's codec refuses.
    Malformed(&'static str),
    /// A state scheme other than scheme 1.
    Scheme(u16),
    /// The state proof is for another account than the one asked for.
    Account,
    /// `scheme1(qmdb_root)` is not the header's `state_root`.
    StateRoot,
    /// The receipt's header is not the anchor, or does not hang from it as the proof claims.
    Anchor,
    /// Commonware's verifier refuses the proof.
    Proof,
    /// The proof is valid but for another block, or another receipt, than the one asked for.
    Block,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TooLarge { what, len, max } => write!(f, "{what} is {len} bytes, over {max}"),
            Self::Malformed(what) => write!(f, "malformed {what}"),
            Self::Scheme(s) => write!(f, "unknown state scheme {s}"),
            Self::Account => write!(f, "the proof is for another account"),
            Self::StateRoot => write!(f, "the proof's root is not the header's state root"),
            Self::Anchor => write!(f, "the receipt's header is not covered by the anchor"),
            Self::Proof => write!(f, "the proof does not verify"),
            Self::Block => write!(f, "the proof is for another block than the one asked for"),
        }
    }
}

impl std::error::Error for Error {}

/// A cursor over untrusted bytes. Every read is bounds-checked; nothing panics.
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    pub(crate) fn take(&mut self, n: usize, what: &'static str) -> Result<&'a [u8], Error> {
        if self.bytes.len() < n {
            return Err(Error::Malformed(what));
        }
        let (head, rest) = self.bytes.split_at(n);
        self.bytes = rest;
        Ok(head)
    }

    pub(crate) fn array<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N], Error> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N, what)?);
        Ok(out)
    }

    pub(crate) fn u8(&mut self, what: &'static str) -> Result<u8, Error> {
        Ok(self.array::<1>(what)?[0])
    }

    pub(crate) fn u16(&mut self, what: &'static str) -> Result<u16, Error> {
        Ok(u16::from_be_bytes(self.array(what)?))
    }

    pub(crate) fn u32(&mut self, what: &'static str) -> Result<u32, Error> {
        Ok(u32::from_be_bytes(self.array(what)?))
    }

    pub(crate) fn u64(&mut self, what: &'static str) -> Result<u64, Error> {
        Ok(u64::from_be_bytes(self.array(what)?))
    }

    /// The rest of the input, consuming it.
    pub(crate) fn rest(&mut self) -> &'a [u8] {
        core::mem::take(&mut self.bytes)
    }

    pub(crate) fn finish(&self) -> Result<(), Error> {
        if self.bytes.is_empty() {
            Ok(())
        } else {
            Err(Error::Malformed("trailing bytes"))
        }
    }
}

/// A length that must fit its field and its bound.
pub(crate) fn bounded(len: usize, max: usize, what: &'static str) -> Result<usize, Error> {
    if len > max {
        Err(Error::TooLarge { what, len, max })
    } else {
        Ok(len)
    }
}
