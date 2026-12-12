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
use commonware_codec::{EncodeSize as _, RangeCfg};
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};

/// HeaderV1's fixed prefix and the whole header's bound (wallet-trust, HeaderV1).
pub const HEADER_PREFIX: usize = 249;
pub const HEADER_MAX: usize = 1_024;
pub(crate) const HEADER_VERSION: u8 = 0x01;
const BLOCK_TAG: &[u8] = b"KESTREL-BLOCK";

/// Provisional bounds (storage spec O-S4), derived from the design until the protocol and
/// execution specs fix them. A block carries at most `BLOCK_BYTES` of transactions, sized so a
/// coded block leaves a 50 Mbps leader in about 100 ms (design, Bandwidth); the smallest
/// transaction is a plain transfer of about 2,600 bytes (design, Transaction format).
pub const BLOCK_BYTES: usize = 1 << 20;
pub const SMALLEST_TX_BYTES: usize = 2_600;
/// One receipt per transaction.
pub const MAX_RECEIPTS: usize = BLOCK_BYTES / SMALLEST_TX_BYTES;
/// A transaction writes at most its sender's balance, its recipient's balance and its sender's
/// key record; a block adds at most 256 records of its own (fees and rewards).
pub const MAX_CHANGES: usize = 3 * MAX_RECEIPTS + 256;
/// One encoded WAL entry. A transaction's state writes are smaller than the transaction, so an
/// entry is bounded by the block's bytes plus its receipts and header; twice the block bytes.
pub const MAX_ENTRY_BYTES: usize = 2 * BLOCK_BYTES;
/// Certified, unfinalized blocks held at once, and their entry bytes (G1). Certification answers
/// failure beyond either.
pub const MAX_PENDING_BLOCKS: usize = 32;
pub const MAX_PENDING_BYTES: usize = 16 * MAX_ENTRY_BYTES;

/// A certified block as execution hands it to storage: the header bytes, the block's state
/// changes (one batch, Q2) and its receipts in transaction order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub header: Vec<u8>,
    pub changes: Changes,
    pub receipts: Vec<Receipt>,
}

/// The WAL entry: CW's codec over its kind and the block's three parts (O-S4).
pub(super) type Entry = (u8, Vec<u8>, Changes, Vec<Receipt>);
pub(super) type EntryCfg = (
    (),
    (RangeCfg<usize>, ()),
    (RangeCfg<usize>, ((), (RangeCfg<usize>, ()))),
    (RangeCfg<usize>, ()),
);

/// The header's and receipts' codec bounds, shared by the WAL entry and the retained-block
/// archive (R3).
pub(super) fn header_cfg() -> (RangeCfg<usize>, ()) {
    (RangeCfg::new(HEADER_PREFIX..=HEADER_MAX), ())
}

pub(super) fn receipts_cfg() -> (RangeCfg<usize>, ()) {
    (RangeCfg::new(0..=MAX_RECEIPTS), ())
}

pub(super) fn entry_cfg() -> EntryCfg {
    (
        (),
        header_cfg(),
        (
            RangeCfg::new(0..=MAX_CHANGES),
            ((), (RangeCfg::new(VALUE_MIN..=VALUE_MAX), ())),
        ),
        receipts_cfg(),
    )
}

/// What a WAL entry holds (O-S4, Y5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Kind 0: a block certified through G1, with its changes.
    Executed,
    /// Kind 1: a synced boundary entry, X's header and receipts with no changes (Y5). It is
    /// never executed or re-applied (G4).
    Synced,
}

pub(super) const EXECUTED: u8 = 0;
pub(super) const SYNCED: u8 = 1;

/// A decoded entry's kind and block. Any other kind, or a synced entry with changes, is a
/// malformed frame: the caller reports it as corruption.
pub(super) fn logged((kind, header, changes, receipts): Entry) -> Result<(Kind, Block), String> {
    let kind = match kind {
        EXECUTED => Kind::Executed,
        SYNCED if changes.is_empty() => Kind::Synced,
        SYNCED => return Err("a WAL entry of kind 1 (synced boundary entry) has changes".into()),
        other => return Err(format!("a WAL entry has unknown kind {other}")),
    };
    let block = Block {
        header,
        changes,
        receipts,
    };
    Ok((kind, block))
}

impl Block {
    pub(super) fn into_entry(self) -> Entry {
        (EXECUTED, self.header, self.changes, self.receipts)
    }

    /// The encoded size of its WAL entry, its kind byte included.
    pub fn entry_bytes(&self) -> usize {
        1 + self.header.encode_size() + self.changes.encode_size() + self.receipts.encode_size()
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
    /// Non-zero exactly at genesis and at a terminal header: the hash of the committee record
    /// it commits to (wallet-trust, Header fields).
    pub next_committee: Digest,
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
            next_committee: digest_at(217),
            digest: block_digest(bytes),
        })
    }
}

/// The block digest: `H("KESTREL-BLOCK", header bytes)` (wallet-trust, Definitions).
pub fn block_digest(header: &[u8]) -> Digest {
    Sha256::hash(&[BLOCK_TAG, header])
}
