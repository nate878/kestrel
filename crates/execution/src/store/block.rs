//! The S4 stand-in for an executed block, and the provisional write-ahead log entry.
//!
//! The protocol spec will own the header and the execution spec the write-ahead log format
//! (storage spec, Scope). Until then this reads only the HeaderV1 prefix the wallet-trust spec
//! fixes, and a WAL entry is `(header bytes, changes, receipts)` in CW's codec, bounded on read.

use super::Reject;
use crate::{
    receipts::Receipt,
    state::{Changes, VALUE_MAX, VALUE_MIN},
};
use commonware_codec::{Encode as _, EncodeSize as _, RangeCfg};
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use kestrel_protocol::header::{HEADER_MAX, HEADER_PREFIX, Header, HeaderError};

/// The domain tag of the test path's body commitment.
const BODY_TAG: &[u8] = b"KESTREL-TEST-BODY";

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

/// An executed block as execution hands it to storage: the header bytes, the block's state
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
    /// Kind 0: a finalized block, written at commit (G2 step 1), with its changes.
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

/// What the header's `tx_root` must be for a test-path block until 2d (owner, 2026-12-13):
/// `H("KESTREL-TEST-BODY", changes ‖ receipts)`, each in CW's codec. 2d's blocks bind their body
/// through BV1's `tx_root` and `context_digest` instead.
pub fn body_root(changes: &Changes, receipts: &[Receipt]) -> Digest {
    Sha256::hash(&[BODY_TAG, &changes.encode(), &receipts.to_vec().encode()])
}

/// A block as it enters the store, from consensus or as ancestry: its header read, its counts
/// and size bounded, and its body bound to the header, before any lookup by digest. After
/// this, the header digest is the block's only identity (G1, G5).
pub(crate) fn admit(block: &Block) -> Result<Header, Reject> {
    let header = decode_header(&block.header)?;
    admit_body(block, &header)?;
    Ok(header)
}

/// `admit`'s body half, for delivery, which refuses a gap from the header alone first (G5).
pub(crate) fn admit_body(block: &Block, header: &Header) -> Result<(), Reject> {
    super::commit::check_size(block)?;
    if body_root(&block.changes, &block.receipts) != header.tx_root {
        return Err(Reject::TxRoot);
    }
    Ok(())
}

/// Reads the HeaderV1 prefix (protocol P6), its error as a certification [`Reject`].
pub(crate) fn decode_header(bytes: &[u8]) -> Result<Header, Reject> {
    Header::decode(bytes).map_err(|e| match e {
        HeaderError::Length(n) => Reject::HeaderLength(n),
        HeaderError::Version(v) => Reject::HeaderVersion(v),
    })
}
