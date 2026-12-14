//! T5's pool: at most `count` transactions and `bytes` bytes, verified before they enter. A new
//! transaction evicts the lowest tip per byte (`Priority`, BP2's comparison) until both caps
//! hold; one that would itself be evicted is refused, and nothing changes. A transaction leaves
//! when its sender's nonce passes it, which an included one always does, or when its `recent`
//! leaves the window of the next block (execution V2).

use super::{POOL_BYTES, POOL_COUNT};
use kestrel_execution::ledger::{
    order::Priority,
    validity::{SPACING_MS, in_window},
};
use kestrel_protocol::tx::Transaction;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

type Id = [u8; 32];

/// What [`Pool::insert`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Inserted {
    /// Held, after evicting these (lowest tip per byte first).
    Added { evicted: Vec<Id> },
    /// It would itself be evicted; nothing changed.
    Refused,
    /// Its ID is already held; the held one stays.
    Duplicate,
}

struct Entry {
    tx: Arc<Transaction>,
    priority: Priority,
    recent_ms: u64,
    arrival: u64,
    bytes: usize,
}

pub struct Pool {
    count_cap: usize,
    bytes_cap: usize,
    next_arrival: u64,
    bytes: usize,
    entries: BTreeMap<Id, Entry>,
    /// Highest tip per byte first, so the last is evicted first.
    by_priority: BTreeSet<(Priority, Id)>,
    by_arrival: BTreeMap<u64, Id>,
    /// By the time of the block each names, then arrival.
    by_recent: BTreeMap<(u64, u64), Id>,
    /// Each sender's (nonce, ID). `Address` has no `Ord`, so senders are keyed by their hash.
    by_sender: BTreeMap<Id, BTreeSet<(u64, Id)>>,
}

impl Default for Pool {
    fn default() -> Self {
        Self::new()
    }
}

impl Pool {
    /// T5's caps: [`POOL_COUNT`] transactions and [`POOL_BYTES`].
    pub fn new() -> Self {
        Self::with_caps(POOL_COUNT, POOL_BYTES)
    }

    pub(super) fn with_caps(count_cap: usize, bytes_cap: usize) -> Self {
        Self {
            count_cap,
            bytes_cap,
            next_arrival: 0,
            bytes: 0,
            entries: BTreeMap::new(),
            by_priority: BTreeSet::new(),
            by_arrival: BTreeMap::new(),
            by_recent: BTreeMap::new(),
            by_sender: BTreeMap::new(),
        }
    }

    /// Adds a verified `tx`, whose `recent` names a block at `recent_ms`.
    pub fn insert(&mut self, tx: Arc<Transaction>, recent_ms: u64) -> Inserted {
        let id = tx.id();
        if self.entries.contains_key(&id) {
            return Inserted::Duplicate;
        }
        let arrival = self.next_arrival;
        // Unreachable in practice, but an arrival is never reused.
        let Some(next_arrival) = arrival.checked_add(1) else {
            return Inserted::Refused;
        };
        let priority = Priority::of(&tx, arrival);
        let bytes = tx.encoded_len();
        // Which entries must leave, lowest first, decided before anything changes.
        let (mut count, mut total) = (self.entries.len() + 1, self.bytes.saturating_add(bytes));
        let mut evicted = Vec::new();
        let mut lowest = self.by_priority.iter().rev();
        while count > self.count_cap || total > self.bytes_cap {
            match lowest.next() {
                Some((held, held_id)) if *held > priority => {
                    let held_bytes = self.entries.get(held_id).map_or(0, |e| e.bytes);
                    evicted.push(*held_id);
                    count -= 1;
                    total = total.saturating_sub(held_bytes);
                }
                _ => return Inserted::Refused,
            }
        }
        for gone in &evicted {
            self.remove(gone);
        }
        self.next_arrival = next_arrival;
        self.bytes = self.bytes.saturating_add(bytes);
        self.by_priority.insert((priority, id));
        self.by_arrival.insert(arrival, id);
        self.by_recent.insert((recent_ms, arrival), id);
        self.by_sender
            .entry(*tx.sender.hash())
            .or_default()
            .insert((tx.nonce, id));
        self.entries.insert(
            id,
            Entry {
                tx,
                priority,
                recent_ms,
                arrival,
                bytes,
            },
        );
        Inserted::Added { evicted }
    }

    /// After a commit that left the published tip at `tip_ms`: every transaction of a sender in
    /// `nonces` (by sender hash) below its new nonce leaves, and so does every transaction whose
    /// `recent` is out of the window of a block on the tip, at `tip_ms + 50` or later. Returns
    /// the IDs that left.
    pub fn committed(&mut self, nonces: &BTreeMap<Id, u64>, tip_ms: u64) -> Vec<Id> {
        let mut gone = Vec::new();
        for (sender, nonce) in nonces {
            if let Some(held) = self.by_sender.get(sender) {
                gone.extend(held.range(..(*nonce, [0; 32])).map(|(_, id)| *id));
            }
        }
        // With no child time after the tip (BV1), no block can include anything.
        let earliest = tip_ms.checked_add(SPACING_MS);
        gone.extend(
            self.by_recent
                .iter()
                .take_while(|((recent_ms, _), _)| {
                    earliest.is_none_or(|earliest| !in_window(earliest, *recent_ms))
                })
                .map(|(_, id)| *id),
        );
        gone.retain(|id| self.remove(id));
        gone
    }

    /// The transactions held, in arrival order: `Store::build`'s input.
    pub fn candidates(&self) -> Vec<Arc<Transaction>> {
        self.by_arrival
            .values()
            .filter_map(|id| self.entries.get(id).map(|e| e.tx.clone()))
            .collect()
    }

    /// The transactions held from the sender with this hash.
    pub fn count_of(&self, sender: &Id) -> usize {
        self.by_sender.get(sender).map_or(0, BTreeSet::len)
    }

    pub fn contains(&self, id: &Id) -> bool {
        self.entries.contains_key(id)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The encoded bytes held.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Removes `id` from every index; false if it was not held.
    fn remove(&mut self, id: &Id) -> bool {
        let Some(entry) = self.entries.remove(id) else {
            return false;
        };
        self.bytes = self.bytes.saturating_sub(entry.bytes);
        self.by_priority.remove(&(entry.priority, *id));
        self.by_arrival.remove(&entry.arrival);
        self.by_recent.remove(&(entry.recent_ms, entry.arrival));
        let sender = *entry.tx.sender.hash();
        if let Some(held) = self.by_sender.get_mut(&sender) {
            held.remove(&(entry.tx.nonce, *id));
            if held.is_empty() {
                self.by_sender.remove(&sender);
            }
        }
        true
    }
}
