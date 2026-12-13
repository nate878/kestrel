//! The S4 stand-in for an executed block, and the write-ahead log entry (execution spec, WAL
//! entry). The header, its bounds and the block limits are the protocol crate's (P6).

use super::Reject;
use crate::{
    receipts::Receipt,
    state::{Changes, VALUE_MAX, VALUE_MIN},
};
use commonware_codec::{Encode as _, EncodeSize as _, RangeCfg};
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use kestrel_consensus::finalization::{FINALIZATION_MAX, finalized_block};
use kestrel_protocol::{
    block::{BLOCK_MAX, MAX_TXS},
    header::{HEADER_MAX, HEADER_PREFIX, Header, HeaderError, block_digest},
};

/// The domain tag of the test path's body commitment.
const BODY_TAG: &[u8] = b"KESTREL-TEST-BODY";

/// One receipt per transaction, and the block's tip receipt (protocol spec).
pub const MAX_RECEIPTS: usize = MAX_TXS + 1;
/// A transaction writes at most its sender's balance, its recipient's balance and its sender's
/// key record; a block adds at most 256 records of its own (fees and rewards).
pub const MAX_CHANGES: usize = 3 * MAX_RECEIPTS + 256;
/// One encoded WAL entry. A transaction's state writes are smaller than the transaction, so an
/// entry is bounded by the block's bytes plus its receipts and header; twice the block bytes.
pub const MAX_ENTRY_BYTES: usize = 2 * BLOCK_MAX;

/// An executed block as execution hands it to storage: the header bytes, the block's state
/// changes (one batch, Q2) and its receipts in transaction order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub header: Vec<u8>,
    pub changes: Changes,
    pub receipts: Vec<Receipt>,
}

/// The WAL entry: CW's codec over its kind, the block's three parts and a finalization, which
/// only a synced entry holds (execution spec, WAL entry).
pub(super) type Entry = (u8, Vec<u8>, Changes, Vec<Receipt>, Vec<u8>);
pub(super) type EntryCfg = (
    (),
    (RangeCfg<usize>, ()),
    (RangeCfg<usize>, ((), (RangeCfg<usize>, ()))),
    (RangeCfg<usize>, ()),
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
        (RangeCfg::new(0..=FINALIZATION_MAX), ()),
    )
}

/// What a WAL entry holds (execution spec, WAL entry; storage Y5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Kind 0: a finalized block, written at commit (G2 step 1), with its changes.
    Executed,
    /// Kind 1: a synced boundary entry, X's header and receipts with no changes, and X's
    /// finalization (Y5). It is never executed or re-applied (G4).
    Synced,
}

pub(super) const EXECUTED: u8 = 0;
pub(super) const SYNCED: u8 = 1;

/// A decoded entry: its kind, its block and, for a synced entry, X's finalization. Any other
/// kind, a synced entry with changes or without a finalization of its own block, or a
/// finalized block's entry with a finalization, is a malformed frame: the caller reports it as
/// corruption.
pub(super) fn logged(
    (kind, header, changes, receipts, finalization): Entry,
) -> Result<(Kind, Block, Vec<u8>), String> {
    let kind = match kind {
        EXECUTED if finalization.is_empty() => Kind::Executed,
        EXECUTED => {
            return Err("a WAL entry of kind 0 (finalized block) holds a finalization".into());
        }
        SYNCED if !changes.is_empty() => {
            return Err("a WAL entry of kind 1 (synced boundary entry) has changes".into());
        }
        SYNCED if finalized_block(&finalization) != Some(block_digest(&header)) => {
            return Err(
                "a WAL entry of kind 1 (synced boundary entry) holds no finalization of its block"
                    .into(),
            );
        }
        SYNCED => Kind::Synced,
        other => return Err(format!("a WAL entry has unknown kind {other}")),
    };
    let block = Block {
        header,
        changes,
        receipts,
    };
    Ok((kind, block, finalization))
}

impl Block {
    pub(super) fn into_entry(self) -> Entry {
        (
            EXECUTED,
            self.header,
            self.changes,
            self.receipts,
            Vec::new(),
        )
    }

    /// The encoded size of its WAL entry, its kind byte and empty finalization included.
    pub fn entry_bytes(&self) -> usize {
        1 + self.header.encode_size()
            + self.changes.encode_size()
            + self.receipts.encode_size()
            + Vec::<u8>::new().encode_size()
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
