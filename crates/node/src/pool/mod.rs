//! Transaction admission and the pool (network T2–T5): admission before any signature check, a
//! fair verification queue under one budget, bounded duplicate caches, and a pool that feeds
//! the leader's builder (`Store::build`, execution BP2). The node's tasks drive them with the
//! published store; time comes from the runtime's clock.

mod admission;
#[cfg(test)]
mod admission_tests;
mod cache;
#[cfg(test)]
mod cache_tests;
#[allow(clippy::module_inception)]
mod pool;
#[cfg(test)]
mod pool_tests;
mod queue;

pub use admission::{Admission, Checked, Dropped};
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
/// T2: a transaction's nonce is below the sender's plus this.
pub const NONCE_AHEAD: u64 = 64;
/// T2: a sender's transactions in the pool and the verification queue together.
pub const PER_SENDER: usize = 64;
/// T3: transactions waiting for a signature check.
pub const QUEUE_MAX: usize = 4_096;
/// T3: of those, from any one peer.
pub const QUEUE_PER_PEER: usize = 256;
/// T3: signature checks a second, across peers.
pub const CHECKS_PER_SECOND: u32 = 2_000;
/// T3: checks that may run at once, so a verifier woken by a 1 ms timer keeps the rate.
pub const CHECK_BURST: u32 = 2;
