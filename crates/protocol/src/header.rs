//! The HeaderV1 reader (wallet-trust, HeaderV1): the fields of the fixed prefix that storage, the
//! node and the wallet check, and the block digest. Then M1's whole header (protocol spec,
//! Header): the prefix and `context_digest`.

use crate::reader::{Reader, Short};
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use kestrel_crypto::context::ChainId;

/// HeaderV1's fixed prefix and the whole header's bound (wallet-trust, HeaderV1).
pub const HEADER_PREFIX: usize = 249;
pub const HEADER_MAX: usize = 1_024;
pub const HEADER_VERSION: u8 = 0x01;
/// M1's header: the HeaderV1 prefix, then `context_digest`.
pub const HEADER_M1: usize = HEADER_PREFIX + 32;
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

/// M1's header, every field (protocol spec, Header; wallet-trust, HeaderV1). Its block digest is
/// [`block_digest`] of [`HeaderM1::encode`]. Field values are execution's to check (BV1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeaderM1 {
    pub chain_id: ChainId,
    pub height: u64,
    pub epoch: u64,
    pub timestamp_ms: u64,
    pub parent: Digest,
    pub tx_root: Digest,
    pub receipts_root: Digest,
    pub state_root: Digest,
    pub history_root: Digest,
    pub next_committee: Digest,
    /// `H("KESTREL-CONTEXT", context bytes)`; zero in genesis.
    pub context_digest: Digest,
}

impl HeaderM1 {
    /// Exactly [`HEADER_M1`] bytes with version 1.
    pub fn decode(bytes: &[u8]) -> Result<Self, HeaderError> {
        if bytes.len() != HEADER_M1 {
            return Err(HeaderError::Length(bytes.len()));
        }
        if bytes[0] != HEADER_VERSION {
            return Err(HeaderError::Version(bytes[0]));
        }
        // The length is checked, so no read runs short.
        Self::read(&mut Reader::new(&bytes[1..])).map_err(|_| HeaderError::Length(bytes.len()))
    }

    /// The fields after `version`, in order (struct fields are evaluated as written).
    fn read(r: &mut Reader<'_>) -> Result<Self, Short> {
        Ok(Self {
            chain_id: ChainId(r.array()?),
            height: r.u64()?,
            epoch: r.u64()?,
            timestamp_ms: r.u64()?,
            parent: Digest::from(r.array::<32>()?),
            tx_root: Digest::from(r.array::<32>()?),
            receipts_root: Digest::from(r.array::<32>()?),
            state_root: Digest::from(r.array::<32>()?),
            history_root: Digest::from(r.array::<32>()?),
            next_committee: Digest::from(r.array::<32>()?),
            context_digest: Digest::from(r.array::<32>()?),
        })
    }

    pub fn encode(&self) -> [u8; HEADER_M1] {
        let mut out = [0u8; HEADER_M1];
        let mut at = 0;
        let mut put = |field: &[u8]| {
            out[at..at + field.len()].copy_from_slice(field);
            at += field.len();
        };
        put(&[HEADER_VERSION]);
        put(&self.chain_id.0);
        put(&self.height.to_be_bytes());
        put(&self.epoch.to_be_bytes());
        put(&self.timestamp_ms.to_be_bytes());
        for digest in [
            &self.parent,
            &self.tx_root,
            &self.receipts_root,
            &self.state_root,
            &self.history_root,
            &self.next_committee,
            &self.context_digest,
        ] {
            put(&digest.0);
        }
        out
    }

    /// The block digest: `H("KESTREL-BLOCK", header)`.
    pub fn digest(&self) -> Digest {
        block_digest(&self.encode())
    }
}

/// Version, chain ID, three u64 fields and seven digests fill M1's header exactly.
const _: () = assert!(1 + 32 + 3 * 8 + 7 * 32 == HEADER_M1);
