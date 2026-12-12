//! The receipt proof (wallet-trust, Receipt proof; H1): a receipt in its block's BMT, and the
//! block's header either as the anchor itself (kind 0) or through the anchor's history MMR
//! (kind 1).
//!
//! | Field | Size |
//! | --- | --- |
//! | `format = 0x01` | 1 |
//! | `receipt` | 132 |
//! | `index u32` | 4 |
//! | `bmt_leaf_count u32` ‖ `n u8` (≤ 32) ‖ n × 32 siblings | 5 + 32n |
//! | `header_len u16` ‖ `header` | 2 + ≤ 1,024 |
//! | `anchor_kind u8`: 0 the header is the anchor; 1 through history | 1 |
//! | kind 1 only: `anchor_digest [32]` ‖ `mmr_leaves u64` ‖ `m u8` (≤ 122) ‖ m × 32 digests | 41 + 32m |

use super::{Error, FORMAT, Reader, bounded};
use commonware_cryptography::{Sha256, sha256::Digest};
use commonware_storage::{bmt, merkle::Location};
use kestrel_execution::history::{self, INACTIVE_PEAKS};
use kestrel_protocol::{
    header::{HEADER_MAX, HEADER_PREFIX, Header},
    receipts::{self, RECEIPT_BYTES, Receipt},
};

/// The whole proof's bound (B1).
pub const RECEIPT_PROOF_MAX: usize = 8_192;
/// The BMT's `MAX_LEVELS` (B1).
pub const BMT_MAX_SIBLINGS: usize = 32;
/// The MMR branch bound (B1).
pub const MMR_MAX_DIGESTS: usize = 122;

/// The provisional receipt's version byte (wallet-trust, Receipt).
const RECEIPT_VERSION: u8 = 0x01;

const ITSELF: u8 = 0;
const HISTORY: u8 = 1;

/// How the receipt's header is covered by an anchor the wallet accepted (E4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// Kind 0: the header is itself the anchor.
    Itself,
    /// Kind 1: the header's block digest is leaf `header.height` of the anchor's history MMR,
    /// which holds `mmr_leaves` = the anchor's height leaves.
    History {
        anchor_digest: Digest,
        mmr_leaves: u64,
        digests: Vec<Digest>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptProof {
    pub receipt: Receipt,
    pub index: u32,
    pub branch: bmt::Proof<Digest>,
    pub header: Vec<u8>,
    pub anchor: Anchor,
}

/// A receipt H1 accepted, with where it sits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified {
    pub receipt: Receipt,
    pub index: u32,
    pub height: u64,
    pub block: Digest,
}

fn put_digests(out: &mut Vec<u8>, digests: &[Digest], max: usize) -> Result<(), Error> {
    let n = bounded(digests.len(), max, "branch")?;
    out.push(n as u8);
    for d in digests {
        out.extend_from_slice(d.as_ref());
    }
    Ok(())
}

fn digests(r: &mut Reader<'_>, max: usize) -> Result<Vec<Digest>, Error> {
    let n = bounded(r.u8("branch length")? as usize, max, "branch")?;
    (0..n)
        .map(|_| Ok(Digest::from(r.array::<32>("branch digest")?)))
        .collect()
}

impl ReceiptProof {
    /// The encoding, or [`Error::TooLarge`] past B1.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let header_len = bounded(self.header.len(), HEADER_MAX, "header")?;
        if self.receipt[0] != RECEIPT_VERSION {
            return Err(Error::Malformed("receipt version"));
        }
        let mut out = Vec::with_capacity(RECEIPT_PROOF_MAX);
        out.push(FORMAT);
        out.extend_from_slice(&self.receipt);
        out.extend_from_slice(&self.index.to_be_bytes());
        out.extend_from_slice(&self.branch.leaf_count.to_be_bytes());
        put_digests(&mut out, &self.branch.siblings, BMT_MAX_SIBLINGS)?;
        out.extend_from_slice(&(header_len as u16).to_be_bytes());
        out.extend_from_slice(&self.header);
        match &self.anchor {
            Anchor::Itself => out.push(ITSELF),
            Anchor::History {
                anchor_digest,
                mmr_leaves,
                digests,
            } => {
                out.push(HISTORY);
                out.extend_from_slice(anchor_digest.as_ref());
                out.extend_from_slice(&mmr_leaves.to_be_bytes());
                put_digests(&mut out, digests, MMR_MAX_DIGESTS)?;
            }
        }
        bounded(out.len(), RECEIPT_PROOF_MAX, "receipt proof")?;
        Ok(out)
    }

    /// Decodes exactly, within B1: the whole input is bounded before any field is read, and the
    /// header must be a well-formed HeaderV1 prefix.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        bounded(bytes.len(), RECEIPT_PROOF_MAX, "receipt proof")?;
        let mut r = Reader::new(bytes);
        if r.u8("format")? != FORMAT {
            return Err(Error::Malformed("format"));
        }
        let receipt = r.array::<RECEIPT_BYTES>("receipt")?;
        if receipt[0] != RECEIPT_VERSION {
            return Err(Error::Malformed("receipt version"));
        }
        let index = r.u32("index")?;
        let leaf_count = r.u32("bmt_leaf_count")?;
        let siblings = digests(&mut r, BMT_MAX_SIBLINGS)?;
        let header_len = bounded(r.u16("header_len")? as usize, HEADER_MAX, "header")?;
        if header_len < HEADER_PREFIX {
            return Err(Error::Malformed("header_len"));
        }
        let header = r.take(header_len, "header")?.to_vec();
        Header::decode(&header).map_err(|_| Error::Malformed("header"))?;
        let anchor = match r.u8("anchor_kind")? {
            ITSELF => Anchor::Itself,
            HISTORY => Anchor::History {
                anchor_digest: Digest::from(r.array::<32>("anchor_digest")?),
                mmr_leaves: r.u64("mmr_leaves")?,
                digests: digests(&mut r, MMR_MAX_DIGESTS)?,
            },
            _ => return Err(Error::Malformed("anchor_kind")),
        };
        r.finish()?;
        Ok(Self {
            receipt,
            index,
            branch: bmt::Proof {
                leaf_count,
                siblings,
            },
            header,
            anchor,
        })
    }

    /// H1 against `anchor`, a header the wallet accepted through E4, for receipt `index` of
    /// the block at `height` the wallet asked about: a valid proof for any other block or
    /// receipt is refused (wallet-trust, Proof request and reply).
    pub fn verify(&self, anchor: &Header, height: u64, index: u32) -> Result<Verified, Error> {
        if self.index != index {
            return Err(Error::Block);
        }
        let header = Header::decode(&self.header).map_err(|_| Error::Malformed("header"))?;
        if header.height != height {
            return Err(Error::Block);
        }
        match &self.anchor {
            Anchor::Itself => {
                if header.digest != anchor.digest {
                    return Err(Error::Anchor);
                }
            }
            Anchor::History {
                anchor_digest,
                mmr_leaves,
                digests,
            } => {
                if *anchor_digest != anchor.digest
                    || *mmr_leaves != anchor.height
                    || header.height >= anchor.height
                {
                    return Err(Error::Anchor);
                }
                let proof = history::Proof {
                    leaves: Location::new(*mmr_leaves),
                    inactive_peaks: INACTIVE_PEAKS,
                    digests: digests.clone(),
                };
                if !proof.verify_element_inclusion(
                    &history::hasher(),
                    Location::new(header.height),
                    header.digest.as_ref(),
                    &anchor.history_root,
                ) {
                    return Err(Error::Proof);
                }
            }
        }
        self.branch
            .verify_element_inclusion::<Sha256>(
                self.index,
                &receipts::leaf(&self.receipt),
                &header.receipts_root,
            )
            .map_err(|_| Error::Proof)?;
        Ok(Verified {
            receipt: self.receipt,
            index: self.index,
            height: header.height,
            block: header.digest,
        })
    }
}
