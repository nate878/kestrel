//! T5: the pool's caps, its eviction by tip per byte, and when a transaction leaves it.

use super::{Inserted, POOL_BYTES, POOL_COUNT, Pool};
use commonware_cryptography::sha256::Digest;
use kestrel_crypto::{address::Address, composite::SIGNATURE_LEN, context::ChainId};
use kestrel_protocol::tx::{Keys, Transaction, Transfer};
use std::{collections::BTreeMap, sync::Arc};

fn sender(i: u16) -> Address {
    let mut hash = [0x5a; 32];
    hash[..2].copy_from_slice(&i.to_be_bytes());
    Address::from_hash(hash)
}

/// An unsigned transfer (the pool checks no signature): `keys` makes it a first send of
/// 4,040 bytes, otherwise 2,662. `amount` tells apart two transactions with one nonce.
fn tx(from: u16, nonce: u64, tip: u64, keys: bool, amount: u64) -> Arc<Transaction> {
    Arc::new(Transaction {
        chain_id: ChainId([0xc4; 32]),
        sender: sender(from),
        nonce,
        recent: Digest::from([0x11; 32]),
        max_fee_per_byte: 1_000,
        tip,
        keys: keys.then_some(Keys {
            public_key: [0x22; kestrel_crypto::composite::PUBLIC_KEY_LEN],
            recovery: [0x33; 32],
        }),
        transfer: Transfer {
            recipient: Address::from_hash([0x44; 32]),
            amount,
            reference: 0,
        },
        signature: [0; SIGNATURE_LEN],
    })
}

fn ids(pool: &Pool) -> Vec<[u8; 32]> {
    pool.candidates().iter().map(|t| t.id()).collect()
}

fn added(inserted: Inserted) -> Vec<[u8; 32]> {
    let Inserted::Added { evicted } = inserted else {
        unreachable!("not added: {inserted:?}");
    };
    evicted
}

/// The count cap and the byte cap each force eviction of the lowest tip per byte (the newest
/// on ties); a transaction that would itself be evicted is refused; an evicted lower nonce
/// leaves the sender's count and the byte total exact (Review Focus 3); an ID already held is
/// never replaced.
#[test]
fn pool_bounds_and_eviction() {
    assert_eq!((POOL_COUNT, POOL_BYTES), (10_000, 64 << 20));

    // The count cap: 10,000 equal-ratio transfers from 200 senders, then one with a higher tip.
    let mut pool = Pool::new();
    let all: Vec<_> = (0..POOL_COUNT as u64)
        .map(|i| tx((i % 200) as u16, i / 200, 1_000, false, 1))
        .collect();
    for t in &all {
        assert!(added(pool.insert(t.clone(), 0)).is_empty());
    }
    assert_eq!(pool.len(), POOL_COUNT);
    let rich = tx(999, 0, 2_000, false, 1);
    assert_eq!(
        added(pool.insert(rich.clone(), 0)),
        [all[POOL_COUNT - 1].id()]
    );
    assert_eq!(pool.len(), POOL_COUNT);
    assert!(matches!(
        pool.insert(tx(998, 0, 0, false, 1), 0),
        Inserted::Refused
    ));
    assert_eq!(pool.len(), POOL_COUNT);
    assert!(matches!(pool.insert(rich, 0), Inserted::Duplicate));

    // The byte cap, three plain transfers' worth.
    let mut pool = Pool::with_caps(10, 3 * 2_662);
    let low = tx(1, 0, 10, false, 1);
    let mid = tx(2, 0, 20, false, 1);
    let high = tx(3, 0, 30, false, 1);
    for t in [&low, &mid, &high] {
        assert!(added(pool.insert(t.clone(), 0)).is_empty());
    }
    assert_eq!(added(pool.insert(tx(4, 0, 40, false, 1), 0)), [low.id()]);
    assert_eq!(pool.bytes(), 3 * 2_662);
    let mut tiny = Pool::with_caps(10, 2_662);
    assert!(matches!(
        tiny.insert(tx(5, 0, 1 << 40, true, 1), 0),
        Inserted::Refused
    ));
    assert_eq!((tiny.len(), tiny.bytes()), (0, 0));

    // A sender's lower nonce is the one evicted.
    let mut pool = Pool::with_caps(2, POOL_BYTES);
    let a0 = tx(1, 0, 1, false, 1);
    let a1 = tx(1, 1, 100, false, 1);
    added(pool.insert(a0.clone(), 0));
    added(pool.insert(a1.clone(), 0));
    assert_eq!(added(pool.insert(tx(2, 0, 50, false, 1), 0)), [a0.id()]);
    assert_eq!(pool.count_of(sender(1).hash()), 1);
    assert_eq!(pool.bytes(), 2 * 2_662);
    assert_eq!(ids(&pool), [a1.id(), tx(2, 0, 50, false, 1).id()]);
    // Room again: the evicted ID enters anew, after the others.
    let mut roomy = Pool::with_caps(3, POOL_BYTES);
    for t in pool.candidates() {
        added(roomy.insert(t, 0));
    }
    assert!(added(roomy.insert(a0.clone(), 0)).is_empty());
    assert_eq!(roomy.count_of(sender(1).hash()), 2);

    // Mixed sizes: a first send (4,040 bytes) needs two plain transfers to leave. A refusal
    // decided after one eviction was staged changes nothing (Codex 4a round 1).
    let mut pool = Pool::with_caps(10, 3 * 2_662);
    let (p1, p2, p3) = (
        tx(1, 0, 10, false, 1),
        tx(2, 0, 20, false, 1),
        tx(3, 0, 900, false, 1),
    );
    for t in [&p1, &p2, &p3] {
        added(pool.insert(t.clone(), 0));
    }
    let before = (ids(&pool), pool.len(), pool.bytes());
    // Its ratio (20 / 4,040) is above p1's (10 / 2,662) and below p2's (20 / 2,662): p1 would
    // leave, then p2 could not.
    assert!(matches!(
        pool.insert(tx(4, 0, 20, true, 1), 0),
        Inserted::Refused
    ));
    assert_eq!((ids(&pool), pool.len(), pool.bytes()), before);
    let first = tx(4, 0, 10_000, true, 1);
    let mut gone = added(pool.insert(first.clone(), 0));
    gone.sort();
    let mut want = vec![p1.id(), p2.id()];
    want.sort();
    assert_eq!(gone, want);
    assert_eq!(ids(&pool), [p3.id(), first.id()]);
    assert_eq!(pool.bytes(), 2_662 + 4_040);
    for gone in [&p1, &p2] {
        assert_eq!(pool.count_of(gone.sender.hash()), 0);
    }

    // A copy with other signature bytes has the same ID: held already, so never replaced.
    let mut copy = (*p3).clone();
    copy.signature[0] ^= 1;
    assert!(matches!(
        pool.insert(Arc::new(copy), 0),
        Inserted::Duplicate
    ));
    assert_eq!(pool.candidates()[0].signature, p3.signature);
}

/// After a commit, a sender's transactions below its new nonce leave (an included one always
/// does), and so does every transaction whose `recent` a block on the tip can no longer name;
/// the rest stay in arrival order (T5).
#[test]
fn pool_leaves_on_nonce_and_window() {
    let mut pool = Pool::new();
    let (a0, a1, a2) = (
        tx(1, 0, 5, false, 1),
        tx(1, 1, 5, false, 1),
        tx(1, 2, 5, false, 1),
    );
    let a2_twin = tx(1, 2, 5, false, 2);
    let b0 = tx(2, 0, 5, false, 1);
    for t in [&a0, &b0, &a1, &a2, &a2_twin] {
        added(pool.insert(t.clone(), 5_000));
    }
    let old = tx(3, 0, 5, false, 1);
    added(pool.insert(old.clone(), 1_000));

    let nonces = BTreeMap::from([(*sender(1).hash(), 2)]);
    let mut gone = pool.committed(&nonces, 1_000);
    gone.sort();
    let mut want = vec![a0.id(), a1.id()];
    want.sort();
    assert_eq!(gone, want);
    assert_eq!(pool.count_of(sender(1).hash()), 2);

    // `old` names a block at 1,000 ms. A block on a tip at 600,949 ms is at least 600,999 ms,
    // inside the window; on a tip at 600,950 ms it is 601,000 ms, outside.
    assert!(pool.committed(&BTreeMap::new(), 600_949).is_empty());
    assert_eq!(pool.committed(&BTreeMap::new(), 600_950), [old.id()]);
    assert_eq!(ids(&pool), [b0.id(), a2.id(), a2_twin.id()]);
    assert_eq!(pool.len(), 3);
    assert_eq!(pool.bytes(), 3 * 2_662);

    // A tip from which no child time can follow (BV1) leaves nothing a block could include.
    assert_eq!(pool.committed(&BTreeMap::new(), u64::MAX - 10).len(), 3);
    assert!(pool.is_empty());
    assert_eq!(pool.bytes(), 0);

    // A removed transaction can enter the same pool again.
    added(pool.insert(a0.clone(), 5_000));
    assert_eq!(ids(&pool), [a0.id()]);
}
