//! The S4 stand-in for a certified block, and the provisional write-ahead log entry.
//!
//! The protocol spec will own the header and the execution spec the write-ahead log format
//! (storage spec, Scope). Until then this reads only the HeaderV1 prefix the wallet-trust spec
//! fixes, and a WAL entry is `(header bytes, changes, receipts)` in CW's codec, bounded on read.

use super::Reject;
use crate::{
    receipts::Receipt,
    state::{Changes, VALUE_MAX, VALUE_MIN},
};
use commonware_codec::RangeCfg;
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};

/// HeaderV1's fixed prefix and the whole header's bound (wallet-trust, HeaderV1).
pub const HEADER_PREFIX: usize = 249;
pub const HEADER_MAX: usize = 1_024;
const HEADER_VERSION: u8 = 0x01;
const BLOCK_TAG: &[u8] = b"KESTREL-BLOCK";

/// Provisional bounds on one block, until the protocol spec fixes the block byte limit
/// (storage spec, Limits: receipts per block). They bound a WAL entry's decoding and one
/// receipt-tree rebuild.
pub const MAX_RECEIPTS: usize = 65_536;
pub const MAX_CHANGES: usize = 2 * MAX_RECEIPTS + 1_024;

/// A certified block as execution hands it to storage: the header bytes, the block's state
/// changes (one batch, Q2) and its receipts in transaction order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub header: Vec<u8>,
    pub changes: Changes,
    pub receipts: Vec<Receipt>,
}

/// The WAL entry: CW's codec over the block's three parts.
pub(super) type Entry = (Vec<u8>, Changes, Vec<Receipt>);
pub(super) type EntryCfg = (
    (RangeCfg<usize>, ()),
    (RangeCfg<usize>, ((), (RangeCfg<usize>, ()))),
    (RangeCfg<usize>, ()),
);

pub(super) fn entry_cfg() -> EntryCfg {
    (
        (RangeCfg::new(HEADER_PREFIX..=HEADER_MAX), ()),
        (
            RangeCfg::new(0..=MAX_CHANGES),
            ((), (RangeCfg::new(VALUE_MIN..=VALUE_MAX), ())),
        ),
        (RangeCfg::new(0..=MAX_RECEIPTS), ()),
    )
}

impl From<Entry> for Block {
    fn from((header, changes, receipts): Entry) -> Self {
        Self {
            header,
            changes,
            receipts,
        }
    }
}

impl Block {
    pub(super) fn entry(&self) -> Entry {
        (
            self.header.clone(),
            self.changes.clone(),
            self.receipts.clone(),
        )
    }
}

/// The HeaderV1 fields storage checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub height: u64,
    pub parent: Digest,
    pub receipts_root: Digest,
    pub state_root: Digest,
    pub history_root: Digest,
    /// `H("KESTREL-BLOCK", header bytes)`.
    pub digest: Digest,
}

impl Header {
    /// Reads the HeaderV1 prefix. Appended fields are allowed up to [`HEADER_MAX`] bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, Reject> {
        if !(HEADER_PREFIX..=HEADER_MAX).contains(&bytes.len()) {
            return Err(Reject::HeaderLength(bytes.len()));
        }
        if bytes[0] != HEADER_VERSION {
            return Err(Reject::HeaderVersion(bytes[0]));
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
            digest: block_digest(bytes),
        })
    }
}

/// The block digest: `H("KESTREL-BLOCK", header bytes)` (wallet-trust, Definitions).
pub fn block_digest(header: &[u8]) -> Digest {
    Sha256::hash(&[BLOCK_TAG, header])
}
