//! The block (protocol spec, Block; P1, P2, P4): `header_len u16 ‖ header ‖ context_len u16 ‖
//! context ‖ tx_count u32 ‖ (tx_len u32 ‖ transaction) × tx_count`.
//!
//! The decoder checks every length against its limit before it allocates for it (P2): the
//! transaction list grows only as transactions decode, and the context is copied last. The context
//! stays opaque here: `kestrel-consensus` checks that it is Commonware's canonical encoding.
//! Whether the header's roots and digests match the body is execution's (BV1).

use crate::{
    header::{HEADER_M1, HEADER_MAX, HeaderError, HeaderM1},
    reader::{Reader, Short},
    tx::{TX_MAX, TX_MIN, Transaction, TxError},
};
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use commonware_storage::bmt;

/// A block's bytes, `BLOCK_MAX`.
pub const BLOCK_MAX: usize = 1_048_576;
/// Context bytes. Commonware's encoding is at most 1,474.
pub const CONTEXT_MAX: usize = 1_536;
/// Transactions per block: as many of the smallest transaction, with its length, as fit beside
/// the largest header and context.
pub const MAX_TXS: usize = (BLOCK_MAX - 2 - HEADER_MAX - 2 - CONTEXT_MAX - 4) / (TX_MIN + 4);

const CONTEXT_TAG: &[u8] = b"KESTREL-CONTEXT";
const TX_BYTES_TAG: &[u8] = b"KESTREL-TX-BYTES";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub header: HeaderM1,
    /// Commonware's encoding of the `simplex::Context` the block was proposed under; empty in
    /// genesis.
    pub context: Vec<u8>,
    pub txs: Vec<Transaction>,
}

/// Why bytes are not a block (P1, P2), or why a block cannot be encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockError {
    /// Over `BLOCK_MAX` bytes.
    TooLong(usize),
    /// The field at offset `at` runs past the end of the `len`-byte input.
    Truncated {
        at: usize,
        len: usize,
    },
    /// A `header_len` other than M1's 281.
    HeaderLength(usize),
    Header(HeaderError),
    /// A `context_len` over `CONTEXT_MAX`.
    ContextLength(usize),
    /// A `tx_count` over `MAX_TXS`.
    TxCount(usize),
    /// Transaction `index`'s `tx_len` is over `TX_MAX`.
    TxLength {
        index: usize,
        len: usize,
    },
    /// Transaction `index` is malformed, including a `tx_len` other than its own length.
    Tx {
        index: usize,
        error: TxError,
    },
    /// Bytes after the last transaction.
    Trailing(usize),
}

impl From<Short> for BlockError {
    fn from(s: Short) -> Self {
        Self::Truncated {
            at: s.at,
            len: s.len,
        }
    }
}

impl Block {
    pub fn decode(bytes: &[u8]) -> Result<Self, BlockError> {
        let mut r = Reader::new(bytes);
        let header = Self::header_from(&mut r, bytes.len())?;
        let context_len = usize::from(r.u16()?);
        if context_len > CONTEXT_MAX {
            return Err(BlockError::ContextLength(context_len));
        }
        let context = r.take(context_len)?;
        let tx_count = r.u32()? as usize;
        if tx_count > MAX_TXS {
            return Err(BlockError::TxCount(tx_count));
        }
        // Nothing is reserved up front: the list grows only as transactions decode (P2).
        let mut txs = Vec::new();
        for index in 0..tx_count {
            let len = r.u32()? as usize;
            if len > TX_MAX {
                return Err(BlockError::TxLength { index, len });
            }
            let tx = Transaction::decode(r.take(len)?)
                .map_err(|error| BlockError::Tx { index, error })?;
            txs.push(tx);
        }
        if r.remaining() != 0 {
            return Err(BlockError::Trailing(r.remaining()));
        }
        Ok(Self {
            header,
            context: context.to_vec(),
            txs,
        })
    }

    /// The header of a block's bytes, read as [`Block::decode`] reads it, and nothing after it:
    /// a gap is refused from the header alone (storage G5).
    pub fn read_header(bytes: &[u8]) -> Result<HeaderM1, BlockError> {
        Self::header_from(&mut Reader::new(bytes), bytes.len())
    }

    /// The bound on the whole block, then `header_len` and the header.
    fn header_from(r: &mut Reader<'_>, len: usize) -> Result<HeaderM1, BlockError> {
        if len > BLOCK_MAX {
            return Err(BlockError::TooLong(len));
        }
        let header_len = usize::from(r.u16()?);
        if header_len != HEADER_M1 {
            return Err(BlockError::HeaderLength(header_len));
        }
        HeaderM1::decode(r.take(header_len)?).map_err(BlockError::Header)
    }

    /// The exact bytes. Refuses a block the decoder would refuse for its limits.
    pub fn encode(&self) -> Result<Vec<u8>, BlockError> {
        if self.context.len() > CONTEXT_MAX {
            return Err(BlockError::ContextLength(self.context.len()));
        }
        if self.txs.len() > MAX_TXS {
            return Err(BlockError::TxCount(self.txs.len()));
        }
        let len = 2
            + HEADER_M1
            + 2
            + self.context.len()
            + 4
            + self
                .txs
                .iter()
                .map(|tx| 4 + tx.encoded_len())
                .sum::<usize>();
        if len > BLOCK_MAX {
            return Err(BlockError::TooLong(len));
        }
        let mut out = Vec::with_capacity(len);
        out.extend_from_slice(&(HEADER_M1 as u16).to_be_bytes());
        out.extend_from_slice(&self.header.encode());
        out.extend_from_slice(&(self.context.len() as u16).to_be_bytes());
        out.extend_from_slice(&self.context);
        out.extend_from_slice(&(self.txs.len() as u32).to_be_bytes());
        for tx in &self.txs {
            out.extend_from_slice(&(tx.encoded_len() as u32).to_be_bytes());
            out.extend_from_slice(&tx.encode());
        }
        Ok(out)
    }

    /// The block digest: `H("KESTREL-BLOCK", header)` (P4).
    pub fn digest(&self) -> Digest {
        self.header.digest()
    }
}

/// `context_digest`: `H("KESTREL-CONTEXT", context bytes)` (P4).
pub fn context_digest(context: &[u8]) -> Digest {
    Sha256::hash(&[CONTEXT_TAG, context])
}

/// `tx_root`: Commonware's BMT root over `H("KESTREL-TX-BYTES", transaction)` for each
/// transaction's exact bytes, signature included, in block order (P4).
pub fn tx_root(txs: &[Transaction]) -> Digest {
    let mut builder = bmt::Builder::<Sha256>::new(txs.len());
    for tx in txs {
        builder.add(&Sha256::hash(&[TX_BYTES_TAG, &tx.encode()]));
    }
    builder.build().root()
}
