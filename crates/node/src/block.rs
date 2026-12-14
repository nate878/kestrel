//! The block CW's coded marshal, shards and Simplex carry: a Kestrel block's exact bytes
//! (protocol spec, Block), with its header and consensus context read once (decision 0041,
//! D-3). Its digest is the block digest (protocol P4), so marshal, the certificates and the
//! store name a block by the same 32 bytes. On the wire it is CW's length-prefixed bytes.
//!
//! The codec checks only what a block must be to be carried: it decodes (P1, P2) within
//! `BLOCK_MAX`, its body is the one its header binds (BV1's `tx_root` and `context_digest`), and
//! its context is CW's canonical encoding (or genesis's derived one). Whether it is valid is the
//! store's (execution BV1, V; storage G1).

use bytes::{BufMut, Bytes};
use commonware_codec::{Buf, EncodeSize, Error as CodecError, RangeCfg, Read, Write, varint::UInt};
use commonware_consensus::simplex::types::Context;
use commonware_consensus::types::Height;
use commonware_consensus::{BoundedBlock, CertifiableBlock, Heightable};
use commonware_cryptography::Digestible;
use commonware_cryptography::sha256::Digest;
use kestrel_consensus::context::{ContextError, canonical_context};
use kestrel_consensus::genesis::{Coded, genesis_context};
use kestrel_consensus::key::ValidatorKey;
use kestrel_execution::ledger::validity::{BlockReject, bind_body};
use kestrel_protocol::block::{BLOCK_MAX, Block as Raw, BlockError as RawError};
use kestrel_protocol::header::HeaderM1;

/// A coded commitment over [`Block`]s.
pub type Commit = Coded<Block>;
/// The consensus context a block is proposed under.
pub type Ctx = Context<Commit, ValidatorKey>;

#[derive(Clone, Debug)]
pub struct Block {
    bytes: Bytes,
    header: HeaderM1,
    context: Ctx,
    digest: Digest,
}

/// Why bytes are not a block marshal can carry.
#[derive(Debug)]
pub enum BlockError {
    /// The bytes are not a Kestrel block (protocol P1, P2).
    Raw(RawError),
    /// A block above genesis whose context is not CW's canonical encoding.
    Context(ContextError),
    /// The body is not the one the header commits to: `tx_root` or `context_digest` (BV1's
    /// binding items, which the store checks again).
    Bind(BlockReject),
    /// Genesis carries transactions or a non-zero `context_digest`, or a block other than
    /// genesis was given as genesis.
    Genesis,
}

impl Block {
    /// The block whose exact bytes are `bytes`. Genesis (height 0) carries no context bytes, and
    /// its context is derived from the committee's first member (`kestrel_consensus::genesis`).
    pub fn new(bytes: Bytes, first_member: &ValidatorKey) -> Result<Self, BlockError> {
        let raw = Raw::decode(&bytes).map_err(BlockError::Raw)?;
        // The digest names the header alone; the body must be the one the header binds, or
        // marshal could carry other bytes under the same digest.
        bind_body(&raw).map_err(BlockError::Bind)?;
        let context = if raw.header.height == 0 {
            // Protocol: genesis has no transactions and a zero `context_digest`; `bind_body`
            // already holds its context bytes empty and `tx_root` to its (empty) list.
            if !raw.txs.is_empty() || raw.header.context_digest != Digest::from([0; 32]) {
                return Err(BlockError::Genesis);
            }
            genesis_context::<Self>(first_member)
        } else {
            canonical_context::<Commit>(&raw.context).map_err(BlockError::Context)?
        };
        Ok(Self {
            digest: raw.digest(),
            header: raw.header,
            context,
            bytes,
        })
    }

    /// Genesis from its bytes: marshal's start (CW `Start::Genesis`).
    pub fn genesis(bytes: &[u8], first_member: &ValidatorKey) -> Result<Self, BlockError> {
        let block = Self::new(Bytes::copy_from_slice(bytes), first_member)?;
        if block.header.height != 0 {
            return Err(BlockError::Genesis);
        }
        Ok(block)
    }

    /// Genesis's coding commitment, Simplex's floor and marshal's start.
    pub fn genesis_commitment(&self, first_member: &ValidatorKey) -> Commit {
        kestrel_consensus::genesis::genesis_commitment::<Self>(self.digest, first_member)
    }

    /// The exact Kestrel bytes the store certifies and delivers.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn header(&self) -> &HeaderM1 {
        &self.header
    }

    /// `bytes` framed as CW's codec carries them, for tests.
    #[cfg(test)]
    pub(crate) fn frame(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        Bytes::copy_from_slice(bytes).write(&mut out);
        out
    }
}

impl Digestible for Block {
    type Digest = Digest;

    fn digest(&self) -> Digest {
        self.digest
    }
}

impl Heightable for Block {
    fn height(&self) -> Height {
        Height::new(self.header.height)
    }
}

impl commonware_consensus::Block for Block {
    fn parent(&self) -> Digest {
        self.header.parent
    }
}

impl CertifiableBlock for Block {
    type Context = Ctx;

    fn context(&self) -> Ctx {
        self.context.clone()
    }
}

impl Write for Block {
    fn write(&self, buf: &mut impl BufMut) {
        self.bytes.write(buf);
    }
}

impl EncodeSize for Block {
    fn encode_size(&self) -> usize {
        self.bytes.encode_size()
    }
}

impl Read for Block {
    /// The committee's first member, which genesis's context names.
    type Cfg = ValidatorKey;

    fn read_cfg(buf: &mut impl Buf, first_member: &ValidatorKey) -> Result<Self, CodecError> {
        let bytes = Bytes::read_cfg(buf, &RangeCfg::from(..=BLOCK_MAX))?;
        Self::new(bytes, first_member)
            .map_err(|_| CodecError::Invalid("kestrel block", "not a block marshal can carry"))
    }
}

impl BoundedBlock for Block {
    fn max_encode_size(_: &ValidatorKey) -> usize {
        UInt(BLOCK_MAX as u32).encode_size() + BLOCK_MAX
    }
}

#[cfg(test)]
#[path = "block_tests.rs"]
mod tests;
