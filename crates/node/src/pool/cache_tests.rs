//! T4: the caches are bounded in entries and in time.

use super::{CACHE_ENTRIES, CACHE_TTL, Expiring};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn at(ms: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(ms)
}

/// At its cap a cache evicts the oldest entry; an entry `ttl` old is gone and one just younger
/// is kept; a clock that steps back expires nothing early and does not panic (Review Focus 5).
#[test]
fn caches_bounded() {
    assert_eq!(CACHE_ENTRIES, 100_000);
    assert_eq!(CACHE_TTL, Duration::from_secs(600));

    let mut cache = Expiring::new(4, CACHE_TTL);
    for key in 1..=5u64 {
        assert!(cache.insert(key, at(key)));
    }
    assert_eq!(cache.len(), 4);
    assert!(!cache.contains(&1, at(6)));
    assert!((2..=5).all(|key| cache.contains(&key, at(6))));
    assert!(!cache.insert(3, at(7)), "a held key is not inserted again");

    let mut cache = Expiring::new(4, CACHE_TTL);
    assert!(cache.insert(9, at(1_000)));
    assert!(cache.contains(&9, at(600_999)));
    assert!(!cache.contains(&9, at(601_000)));
    assert!(
        cache.insert(9, at(601_000)),
        "an expired key can enter again"
    );

    // The clock steps back 100 s between inserts.
    let mut cache = Expiring::new(4, CACHE_TTL);
    assert!(cache.insert(1, at(1_000_000)));
    assert!(cache.insert(2, at(900_000)));
    assert!(cache.contains(&1, at(800_000)));
    // Key 2 is 650 s old but behind key 1, which is not yet expired: kept longer, never shorter.
    assert!(cache.contains(&2, at(1_550_000)));
    assert!(!cache.contains(&1, at(1_600_000)));
    assert!(!cache.contains(&2, at(1_600_000)));
    assert!(cache.is_empty());
}
