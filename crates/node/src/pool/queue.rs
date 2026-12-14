//! T3's verification queue: at most [`QUEUE_MAX`] transactions, [`QUEUE_PER_PEER`] from any one
//! peer, taken from the peers in turn.

use super::{Dropped, QUEUE_MAX, QUEUE_PER_PEER};
use kestrel_protocol::tx::Transaction;
use std::{
    collections::{BTreeMap, VecDeque},
    ops::Bound::{Excluded, Unbounded},
};

pub(super) struct Queue<P: Ord + Clone> {
    peers: BTreeMap<P, VecDeque<Transaction>>,
    len: usize,
    /// The peer served last: the next is the one after it, in key order, wrapping.
    last: Option<P>,
    /// Queued transactions by sender hash (T2's per-sender cap).
    senders: BTreeMap<[u8; 32], usize>,
}

impl<P: Ord + Clone> Queue<P> {
    pub(super) fn new() -> Self {
        Self {
            peers: BTreeMap::new(),
            len: 0,
            last: None,
            senders: BTreeMap::new(),
        }
    }

    /// Queues `tx` from `peer`, unless the queue or the peer's share is full.
    pub(super) fn push(&mut self, peer: P, tx: Transaction) -> Result<(), Dropped> {
        if self.len >= QUEUE_MAX {
            return Err(Dropped::QueueFull);
        }
        let queue = self.peers.entry(peer).or_default();
        if queue.len() >= QUEUE_PER_PEER {
            return Err(Dropped::PeerFull);
        }
        *self.senders.entry(*tx.sender.hash()).or_default() += 1;
        queue.push_back(tx);
        self.len += 1;
        Ok(())
    }

    /// The next transaction, from the peer after the one served last.
    pub(super) fn pop(&mut self) -> Option<(P, Transaction)> {
        let after = self
            .last
            .as_ref()
            .and_then(|last| self.peers.range((Excluded(last), Unbounded)).next());
        let peer = after.or_else(|| self.peers.iter().next())?.0.clone();
        let queue = self.peers.get_mut(&peer)?;
        let tx = queue.pop_front()?;
        if queue.is_empty() {
            self.peers.remove(&peer);
        }
        self.len = self.len.saturating_sub(1);
        let sender = *tx.sender.hash();
        if let Some(n) = self.senders.get_mut(&sender) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.senders.remove(&sender);
            }
        }
        self.last = Some(peer.clone());
        Some((peer, tx))
    }

    pub(super) fn count_of(&self, sender: &[u8; 32]) -> usize {
        self.senders.get(sender).copied().unwrap_or(0)
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }
}
