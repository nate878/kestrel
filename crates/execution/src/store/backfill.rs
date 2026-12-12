//! Y3: the headers and receipts of heights b … X.height, backfilled newest first from a
//! finalized header X (storage spec Y3). Each header must hash to the parent the next accepted
//! one names, starting from X's digest, so the chain hangs from X; each block's receipts must
//! have that header's `receipts_root`. A response is accepted whole or not at all, and any
//! failure is the peer's: it is dropped and another tried, never corruption.

use super::{Header, MAX_RECEIPTS, Retained, decode_header};
use crate::receipts;
use commonware_cryptography::sha256::Digest;

/// The most blocks in one backfill response (Limits).
pub const BACKFILL_BATCH: usize = 256;

/// Why a backfill response was refused (Y3). The peer is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackfillReject {
    /// No blocks, or more than [`BACKFILL_BATCH`].
    Count(usize),
    /// A header that does not decode, and why.
    Header(String),
    /// The block at this height does not hash to the digest the chain from X names.
    Chain {
        height: u64,
    },
    /// A header whose digest the chain names, at another height.
    Height {
        expected: u64,
        got: u64,
    },
    /// A block past b, after the backfill is complete.
    BelowFloor {
        height: u64,
    },
    TooManyReceipts {
        height: u64,
        count: usize,
    },
    /// The receipts' BMT root is not the header's `receipts_root` (R1).
    ReceiptsRoot {
        height: u64,
    },
}

/// A backfill in progress: the next height wanted and the digest it must have.
#[derive(Clone, Debug)]
pub struct Backfill {
    next: Option<(u64, Digest)>,
    floor: u64,
}

impl Backfill {
    /// Backfills from X, already verified through its certificate, down to `floor` (b).
    pub fn new(x: &Header, floor: u64) -> Self {
        Self {
            next: (floor <= x.height).then_some((x.height, x.digest)),
            floor,
        }
    }

    /// Resumes a backfill whose blocks from `next`'s height + 1 up to X are already held
    /// (Y5 step 2): `next` is the height and digest the lowest held block names, or `None`.
    pub(super) fn resume(next: Option<(u64, Digest)>, floor: u64) -> Self {
        Self { next, floor }
    }

    /// The next height wanted, or `None` once b is accepted.
    pub fn next(&self) -> Option<u64> {
        self.next.map(|(height, _)| height)
    }

    /// Checks one response, newest first, and returns its blocks with their headers. Nothing
    /// is accepted from a response that fails.
    pub fn accept(
        &mut self,
        blocks: Vec<Retained>,
    ) -> Result<Vec<(Header, Retained)>, BackfillReject> {
        if blocks.is_empty() || blocks.len() > BACKFILL_BATCH {
            return Err(BackfillReject::Count(blocks.len()));
        }
        let mut next = self.next;
        let mut accepted = Vec::with_capacity(blocks.len());
        for block in blocks {
            let header = decode_header(&block.header)
                .map_err(|r| BackfillReject::Header(format!("{r:?}")))?;
            let Some((height, digest)) = next else {
                return Err(BackfillReject::BelowFloor {
                    height: header.height,
                });
            };
            if header.digest != digest {
                return Err(BackfillReject::Chain { height });
            }
            if header.height != height {
                return Err(BackfillReject::Height {
                    expected: height,
                    got: header.height,
                });
            }
            if block.receipts.len() > MAX_RECEIPTS {
                return Err(BackfillReject::TooManyReceipts {
                    height,
                    count: block.receipts.len(),
                });
            }
            if receipts::root(&block.receipts) != header.receipts_root {
                return Err(BackfillReject::ReceiptsRoot { height });
            }
            next = (height > self.floor).then(|| (height - 1, header.parent));
            accepted.push((header, block));
        }
        self.next = next;
        Ok(accepted)
    }
}
