//! T4's caches: at most `cap` keys, each kept at most `ttl`, the oldest evicted first.

use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, SystemTime},
};

/// A bounded set of keys that expire. Times come from the runtime's clock. An entry expires
/// only once `now` is at least `ttl` past its insertion, so a clock that stepped back keeps
/// entries longer, never shorter.
pub struct Expiring<K: Ord + Copy> {
    cap: usize,
    ttl: Duration,
    at: BTreeMap<K, SystemTime>,
    /// Keys in insertion order, with their insertion time; one per key in `at`.
    order: VecDeque<(SystemTime, K)>,
}

impl<K: Ord + Copy> Expiring<K> {
    pub fn new(cap: usize, ttl: Duration) -> Self {
        Self {
            cap,
            ttl,
            at: BTreeMap::new(),
            order: VecDeque::new(),
        }
    }

    /// Adds `key` at `now`; false if it is already held. At the cap the oldest entry leaves
    /// first.
    pub fn insert(&mut self, key: K, now: SystemTime) -> bool {
        self.expire(now);
        if self.at.contains_key(&key) {
            return false;
        }
        while self.at.len() >= self.cap {
            if !self.pop_oldest() {
                break;
            }
        }
        if self.cap == 0 {
            return false;
        }
        self.at.insert(key, now);
        self.order.push_back((now, key));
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

    /// Removes entries from the oldest end while they are `ttl` old at `now`.
    fn expire(&mut self, now: SystemTime) {
        while let Some(&(at, _)) = self.order.front() {
            let expired = now.duration_since(at).is_ok_and(|age| age >= self.ttl);
            if !expired || !self.pop_oldest() {
                return;
            }
        }
    }

    fn pop_oldest(&mut self) -> bool {
        let Some((at, key)) = self.order.pop_front() else {
            return false;
        };
        if self.at.get(&key) == Some(&at) {
            self.at.remove(&key);
        }
        true
    }
}
