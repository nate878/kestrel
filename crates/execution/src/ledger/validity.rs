//! Block validity (execution spec BV1): the body, header and context checks a block passes
//! before its transactions execute (V1, V3–V6). Its roots are checked after (storage G1).

use super::execute::{Invalid, Params};
use crate::genesis::{self, GenesisError};
use commonware_cryptography::sha256::Digest;
use kestrel_consensus::committee::AdmittedCommittee;
use kestrel_consensus::{
    context::{self, ContextReject},
    key::ValidatorKey,
    leader::Schedule,
};
use kestrel_crypto::address::Address;
use kestrel_protocol::{
    block::{Block, context_digest, tx_root},
    genesis::Genesis,
    header::HeaderM1,
};
use std::collections::BTreeMap;

/// V2: a transaction's `recent` names an ancestor less than this much older than its block.
pub const RECENT_MS: u64 = 600_000;
/// BV1: a block is at least this much later than its parent.
pub const SPACING_MS: u64 = 50;
/// V2's window in heights: BV1's spacing allows at most this many blocks in it.
pub const RECENT_HEIGHTS: u64 = RECENT_MS / SPACING_MS;

/// What a block is checked against, all from the chain's genesis (execution spec F2, BV1). Built
/// only by [`Chain::of`] and never changed, so two values with one chain ID hold the same rules:
/// the chain ID hashes the genesis body they come from (protocol, Genesis).
pub struct Chain {
    params: Params,
    epoch_length: u64,
    schedule: Schedule,
    /// Each member's payout (protocol P5: one per member, in record order).
    payouts: BTreeMap<ValidatorKey, Address>,
}

impl Chain {
    /// From the genesis body's bytes, which must decode (P5), so each member has exactly one
    /// payout, and whose committee must pass W1, as at creation (`Store::create`).
    pub fn of(genesis: &[u8]) -> Result<Self, GenesisError> {
        let genesis = &Genesis::decode(genesis).map_err(GenesisError::Body)?;
        let members = genesis::members(genesis)?;
        let payouts = members
            .iter()
            .map(|m| m.key.clone())
            .zip(genesis.payouts.iter().copied())
            .collect();
        let committee = AdmittedCommittee::admit(members).map_err(GenesisError::Committee)?;
        Ok(Self {
            params: Params::of(genesis),
            epoch_length: genesis.epoch_length,
            schedule: Schedule::new(committee.committee()),
            payouts,
        })
    }

    /// The chain ID and fees (F2).
    pub fn params(&self) -> &Params {
        &self.params
    }

    /// The epoch of a block at `height`: ⌊height / L⌋ (BV1).
    pub fn epoch(&self, height: u64) -> Option<u64> {
        height.checked_div(self.epoch_length)
    }
}

/// Why a block is invalid (BV1), or which transaction is (V, V2).
#[derive(Debug)]
pub enum BlockReject {
    ChainId,
    Height,
    Epoch,
    Timestamp,
    Parent,
    NextCommittee,
    ContextDigest,
    Context(ContextReject),
    /// The leader has no payout: a decoded genesis gives every member one, so this is never met.
    Payout,
    TxRoot,
    /// V2: transaction `index` names no ancestor in the window.
    Recent {
        index: usize,
    },
    Tx(Invalid),
}

/// BV1's items checked before a block is looked up by digest: it is this chain's, and its body
/// is the one its header commits to: `tx_root`, and `context_digest` to the context. Genesis
/// has a zero `context_digest` and carries no context bytes (protocol, Block). A block that
/// passes is the one its header's digest names, under these rules.
pub fn bind(chain: &Chain, block: &Block) -> Result<(), BlockReject> {
    if block.header.chain_id != chain.params.chain_id {
        return Err(BlockReject::ChainId);
    }
    bind_body(block)
}

/// [`bind`]'s body items alone: `tx_root` and the context. The node's consensus block checks
/// them too, so marshal never carries a body its header's digest does not name (decision 0041).
pub fn bind_body(block: &Block) -> Result<(), BlockReject> {
    let header = &block.header;
    if header.tx_root != tx_root(&block.txs) {
        return Err(BlockReject::TxRoot);
    }
    let context_bound = match header.height {
        0 => block.context.is_empty(),
        _ => header.context_digest == context_digest(&block.context),
    };
    if !context_bound {
        return Err(BlockReject::ContextDigest);
    }
    Ok(())
}

/// BV1's header and context items, for a bound `block` on `parent`. The parent must be this
/// chain's too, so rules from another genesis never execute on this chain's state. Returns the
/// payout of the block's leader, to whom E3 credits the tips.
pub fn check(chain: &Chain, block: &Block, parent: &HeaderM1) -> Result<Address, BlockReject> {
    let header = &block.header;
    if parent.chain_id != chain.params.chain_id {
        return Err(BlockReject::ChainId);
    }
    if parent.height.checked_add(1) != Some(header.height) {
        return Err(BlockReject::Height);
    }
    if chain.epoch(header.height) != Some(header.epoch) {
        return Err(BlockReject::Epoch);
    }
    if parent
        .timestamp_ms
        .checked_add(SPACING_MS)
        .is_none_or(|earliest| header.timestamp_ms < earliest)
    {
        return Err(BlockReject::Timestamp);
    }
    if header.parent != parent.digest() {
        return Err(BlockReject::Parent);
    }
    if header.next_committee != Digest::from([0; 32]) {
        return Err(BlockReject::NextCommittee);
    }
    let leader = context::check(
        &block.context,
        header.epoch,
        &header.parent,
        &chain.schedule,
    )
    .map_err(BlockReject::Context)?;
    chain
        .payouts
        .get(leader)
        .copied()
        .ok_or(BlockReject::Payout)
}

/// V2: whether an ancestor at `ancestor_ms` is in the window of a block at `block_ms`.
pub fn in_window(block_ms: u64, ancestor_ms: u64) -> bool {
    block_ms.saturating_sub(ancestor_ms) < RECENT_MS
}
