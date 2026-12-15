//! BP2's order: the next transaction a leader tries is the sender head with the highest tip per
//! byte, ties to the earliest arrival. Each sender's transactions are queued by nonce, then in
//! the same order, so a sender's nonces are offered in turn and a same-nonce replacement with a
//! higher tip is offered before the original (decision 0052, D-2). Every transaction is offered once; the
//! builder skips those that fail V on the running state. [`Priority`] is the one tip-per-byte
//! comparison: the pool evicts by it too (network T5).

use kestrel_protocol::tx::Transaction;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, VecDeque},
};

/// A transaction's rank: the highest tip per byte first, then the earliest arrival.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Priority {
    tip: u64,
    len: u64,
    arrival: u64,
}

impl Priority {
    /// `tx`'s rank, `arrival` being its place in arrival order.
    pub fn of(tx: &Transaction, arrival: u64) -> Self {
        Self {
            tip: tx.tip,
            len: tx.encoded_len() as u64,
            arrival,
        }
    }
}

impl Ord for Priority {
    fn cmp(&self, other: &Self) -> Ordering {
        // a before b when a.tip / a.len > b.tip / b.len, compared without division or floats.
        let ours = u128::from(self.tip) * u128::from(other.len);
        let theirs = u128::from(other.tip) * u128::from(self.len);
        // The fields after arrival, unique within one pool, keep `Ord` consistent with `Eq`.
        theirs
            .cmp(&ours)
            .then(self.arrival.cmp(&other.arrival))
            .then(self.tip.cmp(&other.tip))
            .then(self.len.cmp(&other.len))
    }
}

impl PartialOrd for Priority {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A sender's next transaction.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Head {
    priority: Priority,
    sender: [u8; 32],
}

/// The pool, in arrival order, offered in BP2's order.
pub struct Order<'a> {
    pool: Vec<&'a Transaction>,
    /// Each sender's pool indices by (nonce, `Priority`).
    queues: BTreeMap<[u8; 32], VecDeque<usize>>,
    heads: BTreeSet<Head>,
}

impl<'a> Order<'a> {
    /// `pool` in arrival order.
    pub fn new(pool: impl IntoIterator<Item = &'a Transaction>) -> Self {
        let pool: Vec<&'a Transaction> = pool.into_iter().collect();
        let mut by_sender: BTreeMap<[u8; 32], Vec<usize>> = BTreeMap::new();
        for (arrival, tx) in pool.iter().enumerate() {
            by_sender
                .entry(*tx.sender.hash())
                .or_default()
                .push(arrival);
        }
        let mut order = Self {
            pool,
            queues: BTreeMap::new(),
            heads: BTreeSet::new(),
        };
        for (sender, mut arrivals) in by_sender {
            // At one nonce, by tip per byte, then arrival (D-2).
            arrivals.sort_by_key(|&i| {
                order
                    .pool
                    .get(i)
                    .map(|tx| (tx.nonce, Priority::of(tx, i as u64)))
            });
            let queue: VecDeque<usize> = arrivals.into();
            order.queue_head(sender, &queue);
            order.queues.insert(sender, queue);
        }
        order
    }

    fn queue_head(&mut self, sender: [u8; 32], queue: &VecDeque<usize>) {
        let Some(&arrival) = queue.front() else {
            return;
        };
        if let Some(tx) = self.pool.get(arrival) {
            self.heads.insert(Head {
                priority: Priority::of(tx, arrival as u64),
                sender,
            });
        }
    }
}

impl<'a> Iterator for Order<'a> {
    type Item = &'a Transaction;

    fn next(&mut self) -> Option<&'a Transaction> {
        let head = self.heads.pop_first()?;
        let mut queue = self.queues.remove(&head.sender)?;
        let arrival = queue.pop_front()?;
        self.queue_head(head.sender, &queue);
        if !queue.is_empty() {
            self.queues.insert(head.sender, queue);
        }
        self.pool.get(arrival).copied()
    }
}
