//! T4's caches: at most `cap` keys, each kept at most `ttl`, the oldest evicted first.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, SystemTime},
};

/// A bounded set of keys that expire. Times come from the runtime's clock. Each entry lasts
/// `ttl` from its own insertion time, so a clock that steps back neither expires an entry early
/// nor keeps one past `ttl`. At the cap the entry with the oldest time leaves first.
pub struct Expiring<K: Ord + Copy> {
    cap: usize,
    ttl: Duration,
    at: BTreeMap<K, (SystemTime, u64)>,
    /// Every entry by (insertion time, insertion count): oldest first.
    by_time: BTreeSet<(SystemTime, u64, K)>,
    inserted: u64,
}

impl<K: Ord + Copy> Expiring<K> {
    pub fn new(cap: usize, ttl: Duration) -> Self {
        Self {
            cap,
            ttl,
            at: BTreeMap::new(),
            by_time: BTreeSet::new(),
            inserted: 0,
        }
    }

    /// Adds `key` at `now`; false if it is already held (or the cap is 0). At the cap the
    /// oldest entry leaves first.
    pub fn insert(&mut self, key: K, now: SystemTime) -> bool {
        self.expire(now);
        if self.cap == 0 || self.at.contains_key(&key) {
            return false;
        }
        while self.at.len() >= self.cap {
            let Some((_, _, oldest)) = self.by_time.pop_first() else {
                break;
            };
            self.at.remove(&oldest);
        }
        let count = self.inserted;
        self.inserted = self.inserted.wrapping_add(1);
        self.at.insert(key, (now, count));
        self.by_time.insert((now, count, key));
        true
    }

    /// Whether `key` is held at `now`.
    pub fn contains(&mut self, key: &K, now: SystemTime) -> bool {
        self.expire(now);
        self.at.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.at.len()
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    /// Removes every entry `ttl` old at `now`, oldest time first.
    fn expire(&mut self, now: SystemTime) {
        while let Some(&(at, _, key)) = self.by_time.first() {
            if !now.duration_since(at).is_ok_and(|age| age >= self.ttl) {
                return;
            }
            self.by_time.pop_first();
            self.at.remove(&key);
        }
    }
}
