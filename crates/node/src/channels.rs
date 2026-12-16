//! The node's channels (network C1, C2, PS1): each Commonware component on its own channel, with
//! its frame limit and per-peer rate at burst 1. The limits come from CW's size helpers under
//! Kestrel's configuration, at the largest committee consensus admits (n = 127).
//!
//! - **Two networks (PS1; decision 0052):** the consensus network tracks only the genesis
//!   committee and carries [`CONSENSUS_NETWORK`]; the ingress network, a second CW network on
//!   its own port, tracks the clients and carries [`INGRESS`]. CW accepts a connection only from
//!   a peer it tracks, so a client never reaches a consensus channel.
//! - **Rates:** CW applies a channel's quota per peer, on both sides. Its authenticated
//!   transport queues at most a burst of frames per peer per channel (3 for votes, 1 for the
//!   rest), each at most the network's message limit, [`Limits::max_message_of`] (C2).
//! - **Frame limits:** [`Framed`] drops a frame over its channel's limit before anything decodes
//!   it (C1).

use crate::block::{Block, Commit};
use crate::engine::Variant;
use commonware_codec::MaxEncodeSize as _;
use commonware_consensus::BoundedBlock as _;
use commonware_consensus::marshal::core::Variant as _;
use commonware_consensus::simplex::types::{Certificate, Vote};
use commonware_p2p::{Channel, Message, Receiver};
use commonware_runtime::Quota;
use commonware_utils::NZU32;
use core::num::{NonZeroU32, NonZeroUsize};
use kestrel_consensus::committee::MAX_ADMITTED;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;
use kestrel_protocol::tx::TX_MAX;
use kestrel_wallet::frame::REPLY_MAX;

/// Simplex's votes.
pub const VOTES: Channel = 0;
/// Simplex's certificates.
pub const CERTIFICATES: Channel = 1;
/// Simplex's resolver.
pub const RESOLVER: Channel = 2;
/// Marshal's backfill.
pub const BACKFILL: Channel = 3;
/// The shard engine's block shards.
pub const SHARDS: Channel = 4;
/// State sync (storage Y6; PR 8).
pub const SYNC: Channel = 5;
/// Proof requests and replies (storage P2; PR 7).
pub const PROOFS: Channel = 6;
/// Transactions (network T2; PR 7).
pub const TRANSACTIONS: Channel = 7;

/// Every channel, in id order.
pub const ALL: [Channel; 8] = [
    VOTES,
    CERTIFICATES,
    RESOLVER,
    BACKFILL,
    SHARDS,
    SYNC,
    PROOFS,
    TRANSACTIONS,
];

/// The channels the engine's consensus components take, on the consensus network (PS1).
pub const CONSENSUS: [Channel; 5] = [VOTES, CERTIFICATES, RESOLVER, BACKFILL, SHARDS];
/// Every channel of the consensus network: the engine's five and sync (PR 8).
pub const CONSENSUS_NETWORK: [Channel; 6] = [VOTES, CERTIFICATES, RESOLVER, BACKFILL, SHARDS, SYNC];
/// The ingress network's channels, the only ones clients reach (PS1; decision 0052).
pub const INGRESS: [Channel; 2] = [TRANSACTIONS, PROOFS];

/// Sync's request bound (network table).
pub const SYNC_REQUEST_MAX: usize = 1_024;
/// Sync's reply bound (network table; storage Y6 splits replies to fit).
pub const SYNC_REPLY_MAX: usize = 1_048_576;
/// Sync's frame limit: the larger of the two (C1).
pub const SYNC_MAX: usize = if SYNC_REQUEST_MAX > SYNC_REPLY_MAX {
    SYNC_REQUEST_MAX
} else {
    SYNC_REPLY_MAX
};

/// C2's bound on queued channel input, both networks together.
pub const QUEUED_MAX: usize = 320 * 1024 * 1024;
/// The consensus network's `max_peers`: D1's largest committee (network, Definitions).
pub const CONSENSUS_PEERS: usize = 19;
/// The ingress network's `max_peers`: M1's clients, each listed in the configuration
/// (decision 0052).
pub const CLIENT_PEERS: usize = 4;
/// The ingress network's `max_peers` as CW counts it: the clients and the node itself.
pub const INGRESS_PEERS: usize = CLIENT_PEERS + 1;

/// The votes channel's burst: a member's own votes in one view to one peer (notarize, nullify,
/// finalize), so CW's sender never drops one for its rate (owner, 2026-12-14; decision 0047).
pub const VOTE_BURST: u32 = 3;

/// `channel`'s per-peer burst (C2): `VOTE_BURST` for votes, 1 for every other channel.
pub const fn burst(channel: Channel) -> u32 {
    match channel {
        VOTES => VOTE_BURST,
        _ => 1,
    }
}

/// `channel`'s per-peer rate (network table), at its burst (C2).
pub fn quota(channel: Channel) -> Quota {
    let per_second: NonZeroU32 = match channel {
        VOTES => NZU32!(256),
        CERTIFICATES | RESOLVER | SHARDS => NZU32!(64),
        TRANSACTIONS => NZU32!(512),
        // Backfill, sync and proofs (and any id outside the table: the slowest rate).
        _ => NZU32!(16),
    };
    let burst = NonZeroU32::new(burst(channel)).unwrap_or(NonZeroU32::MIN);
    Quota::per_second(per_second).allow_burst(burst)
}

/// Every channel's frame limit, in bytes (network table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub votes: usize,
    pub certificates: usize,
    pub resolver: usize,
    pub backfill: usize,
    pub shards: usize,
    pub sync: usize,
    pub proofs: usize,
    pub transactions: usize,
}

impl Limits {
    /// The limits under Kestrel's configuration: CW's bounds for its own messages at
    /// n = `MAX_ADMITTED` (127) and `BLOCK_MAX` blocks, with marshal's and the resolver's framing.
    /// `first_member` is the block codec's configuration, which sizes nothing.
    pub fn compute(first_member: &ValidatorKey) -> Self {
        let n = MAX_ADMITTED as u32;
        let block = Block::max_encode_size(first_member);
        Self {
            votes: Vote::<Scheme, Commit>::MAX_ENCODE_SIZE,
            certificates: Certificate::<Scheme, Commit>::max_encode_size(n),
            // A resolver response around the largest certificate, which outsizes a vote and a
            // request (CW `simplex/limits.rs`).
            resolver: commonware_consensus::simplex::max_payload_size::<Scheme, Commit>(n),
            // The larger of marshal's backfill and buffer bounds; the backfill bound is the
            // larger, a block with its notarization (`message_limits_cover_every_kind`).
            backfill: commonware_consensus::marshal::max_payload_size::<Variant, Scheme>(
                n,
                first_member,
            ),
            // The widest shard of a coded block for any committee up to n.
            shards: Variant::max_buffer_payload_size(n, block),
            sync: SYNC_MAX,
            proofs: kestrel_wallet::frame::REQUEST_MAX.max(REPLY_MAX),
            transactions: TX_MAX,
        }
    }

    /// `channel`'s frame limit, or `None` for an id outside the table.
    pub const fn of(&self, channel: Channel) -> Option<usize> {
        match channel {
            VOTES => Some(self.votes),
            CERTIFICATES => Some(self.certificates),
            RESOLVER => Some(self.resolver),
            BACKFILL => Some(self.backfill),
            SHARDS => Some(self.shards),
            SYNC => Some(self.sync),
            PROOFS => Some(self.proofs),
            TRANSACTIONS => Some(self.transactions),
            _ => None,
        }
    }

    /// C2's queued input: per network, each channel's burst × its `max_peers` × its
    /// `MAX_MESSAGE`, summed over both networks.
    pub fn queued(&self) -> usize {
        let network = |channels: &[Channel], peers: usize| -> usize {
            let max = self.max_message_of(channels);
            channels
                .iter()
                .map(|&channel| burst(channel) as usize * peers * max)
                .sum()
        };
        network(&CONSENSUS_NETWORK, CONSENSUS_PEERS) + network(&INGRESS, INGRESS_PEERS)
    }

    /// A network's `MAX_MESSAGE`: the largest frame limit of its `channels`, CW's one message
    /// limit for every channel of that network.
    pub fn max_message_of(&self, channels: &[Channel]) -> usize {
        channels
            .iter()
            .filter_map(|&channel| self.of(channel))
            .max()
            .unwrap_or(0)
    }

    /// The largest frame limit of any channel: one network carrying every channel, as the sim's
    /// single network does until it runs the ingress network (PR 7b).
    pub fn max_message(&self) -> usize {
        self.max_message_of(&ALL)
    }
}

/// A receiver that drops every frame over its channel's limit before anything decodes it (C1).
#[derive(Debug)]
pub struct Framed<R> {
    inner: R,
    limit: usize,
}

impl<R> Framed<R> {
    pub const fn new(inner: R, limit: usize) -> Self {
        Self { inner, limit }
    }
}

impl<R: Receiver> Receiver for Framed<R> {
    type Error = R::Error;
    type PublicKey = R::PublicKey;

    async fn recv(&mut self) -> Result<Message<Self::PublicKey>, Self::Error> {
        loop {
            let (peer, frame) = self.inner.recv().await?;
            if frame.len() <= self.limit {
                return Ok((peer, frame));
            }
        }
    }

    fn capacity(&self) -> NonZeroUsize {
        self.inner.capacity()
    }
}

#[cfg(test)]
#[path = "channels_tests.rs"]
mod tests;
