//! Transaction admission and the pool (network T2–T5): bounded duplicate caches, and a pool
//! that feeds the leader's builder (`Store::build`, execution BP2). Pure structures: the node's
//! tasks pass them the time and the published store.

mod cache;
#[cfg(test)]
mod cache_tests;
#[allow(clippy::module_inception)]
mod pool;
#[cfg(test)]
mod pool_tests;

pub use cache::Expiring;
pub use pool::{Inserted, Pool};

use std::time::Duration;

/// T4: entries in each of the envelope cache and the verified-ID cache.
pub const CACHE_ENTRIES: usize = 100_000;
/// T4: how long a cache entry lasts.
pub const CACHE_TTL: Duration = Duration::from_secs(600);
/// T5: transactions in the pool.
pub const POOL_COUNT: usize = 10_000;
/// T5: the pool's bytes, counted as the transactions' encoded lengths.
pub const POOL_BYTES: usize = 64 << 20;
