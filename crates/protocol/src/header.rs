//! The HeaderV1 reader (wallet-trust, HeaderV1): the fields of the fixed prefix that storage, the
//! node and the wallet check, and the block digest.

use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};

/// HeaderV1's fixed prefix and the whole header's bound (wallet-trust, HeaderV1).
pub const HEADER_PREFIX: usize = 249;
pub const HEADER_MAX: usize = 1_024;
pub const HEADER_VERSION: u8 = 0x01;
const BLOCK_TAG: &[u8] = b"KESTREL-BLOCK";

/// Why bytes are not a HeaderV1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderError {
    /// Shorter than [`HEADER_PREFIX`] or longer than [`HEADER_MAX`].
    Length(usize),
    /// The version byte is not [`HEADER_VERSION`].
    Version(u8),
}

/// The HeaderV1 fields storage checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub height: u64,
    pub parent: Digest,
    pub receipts_root: Digest,
    pub state_root: Digest,
    pub history_root: Digest,
    /// Non-zero exactly at genesis and at a terminal header: the hash of the committee record
    /// it commits to (wallet-trust, Header fields).
    pub next_committee: Digest,
    /// `H("KESTREL-BLOCK", header bytes)`.
    pub digest: Digest,
}

impl Header {
    /// Reads the HeaderV1 prefix. Appended fields are allowed up to [`HEADER_MAX`] bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, HeaderError> {
        if !(HEADER_PREFIX..=HEADER_MAX).contains(&bytes.len()) {
            return Err(HeaderError::Length(bytes.len()));
        }
        if bytes[0] != HEADER_VERSION {
            return Err(HeaderError::Version(bytes[0]));
        }
        let digest_at = |at: usize| -> Digest {
            let mut d = [0u8; 32];
            d.copy_from_slice(&bytes[at..at + 32]);
            Digest::from(d)
        };
        let mut height = [0u8; 8];
        height.copy_from_slice(&bytes[33..41]);
        Ok(Self {
            height: u64::from_be_bytes(height),
            parent: digest_at(57),
            receipts_root: digest_at(121),
            state_root: digest_at(153),
            history_root: digest_at(185),
            next_committee: digest_at(217),
            digest: block_digest(bytes),
        })
    }
}

/// The block digest: `H("KESTREL-BLOCK", header bytes)` (wallet-trust, Definitions).
pub fn block_digest(header: &[u8]) -> Digest {
    Sha256::hash(&[BLOCK_TAG, header])
}
