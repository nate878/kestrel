//! T2 and T3: admission before any signature check, the fair queue and its budget, and the
//! recheck when a transaction leaves the queue.

use super::{
    Admission, CHECK_BURST, CHECKS_PER_SECOND, Checked, Dropped, Inserted, NONCE_AHEAD, PER_SENDER,
    QUEUE_MAX, QUEUE_PER_PEER,
};
use commonware_cryptography::sha256::Digest;
use commonware_runtime::{Clock as _, Runner as _, Supervisor as _, deterministic};
use kestrel_crypto::{
    address::Address,
    composite::{CompositePurpose, CompositeSigningKey, SIGNATURE_LEN},
    context::{ChainId, CompositeContext, CompositeRole},
};
use kestrel_execution::{
    ledger::{
        execute::{Params, Reason},
        order::Order,
        records::{BalanceLeaf, KeyRecord, key_record_key, leaf_key},
    },
    state::Changes,
    store::{
        Block,
        testing::{Ctx, Spec, TestStore, build_custom, digest, extend, layout},
    },
};
use kestrel_protocol::{
    header::HEADER_PREFIX,
    tx::{Keys, Transaction, Transfer},
};
use std::time::Duration;

const PARAMS: Params = Params {
    chain_id: ChainId([0xc4; 32]),
    fee_per_byte: 1_000,
    sig_fee: 100_000,
    creation_fee: 30_000_000,
};
const FUNDS: u64 = 1_000_000_000_000;

struct Wallet {
    key: CompositeSigningKey,
    recovery: [u8; 32],
    address: Address,
}

fn wallet(i: u16) -> Wallet {
    let mut seed = [0x41; 64];
    seed[..2].copy_from_slice(&i.to_be_bytes());
    let key = CompositeSigningKey::from_bytes(&seed, CompositePurpose::AccountSpending).unwrap();
    let recovery = [0x9a; 32];
    let address = Address::wallet_account_from_fingerprint(&key.public_key(), &recovery);
    Wallet {
        key,
        recovery,
        address,
    }
}

/// Each of `funded` holds `FUNDS` at nonce 0; the first `stored` also have their keys stored.
fn accounts(funded: &[Wallet], stored: usize) -> Changes {
    let mut changes = Changes::new();
    for (n, w) in funded.iter().enumerate() {
        let leaf = BalanceLeaf {
            balance: FUNDS,
            nonce: 0,
            has_keys: n < stored,
        };
        changes.insert(leaf_key(&w.address), Some(leaf.encode()));
        if n < stored {
            let record = KeyRecord {
                public_key: *w.key.public_key().as_bytes(),
                recovery: w.recovery,
            };
            changes.insert(key_record_key(&w.address), Some(record.encode()));
        }
    }
    changes
}

fn spec(parent: usize, changes: Changes) -> Spec {
    Spec {
        parent,
        changes,
        receipts: Vec::new(),
        header_len: HEADER_PREFIX,
    }
}

/// A chain of executed blocks on `genesis` (each 1,000 ms after its parent; `more[i]` is block
/// i + 1's changes), and a store at genesis.
async fn chain(ctx: &Ctx, genesis: Changes, more: Vec<Changes>) -> (Vec<Block>, TestStore) {
    let mut specs = vec![spec(0, genesis)];
    specs.extend(more.into_iter().enumerate().map(|(i, c)| spec(i, c)));
    let blocks = build_custom(ctx, "ref", specs).await;
    let store = TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
        .await
        .unwrap();
    (blocks, store)
}

/// A transfer from `w` naming `recent`: `keys` supplies its keys, `sign` signs it, and `amount`
/// tells apart two transactions with one nonce.
fn tx(w: &Wallet, nonce: u64, recent: Digest, keys: bool, sign: bool, amount: u64) -> Transaction {
    let mut t = Transaction {
        chain_id: PARAMS.chain_id,
        sender: w.address,
        nonce,
        recent,
        max_fee_per_byte: PARAMS.fee_per_byte,
        tip: 0,
        keys: keys.then(|| Keys {
            public_key: *w.key.public_key().as_bytes(),
            recovery: w.recovery,
        }),
        transfer: Transfer {
            recipient: Address::from_hash([0x44; 32]),
            amount,
            reference: 0,
        },
        signature: [0; SIGNATURE_LEN],
    };
    if sign {
        let ctx = CompositeContext::new(CompositeRole::Tx, &t.chain_id);
        t.signature = w.key.sign(&ctx, &t.message()).unwrap();
    }
    t
}

fn admission(ctx: &Ctx) -> Admission<Ctx, u16> {
    Admission::new(ctx.child("admission"), PARAMS)
}

/// The next check, waiting on the runtime's timer while the budget is spent; `None` once the
/// queue is empty.
async fn check(
    a: &mut Admission<Ctx, u16>,
    store: &TestStore,
    ctx: &Ctx,
) -> Option<(u16, [u8; 32], Checked)> {
    while a.queued() > 0 {
        if let Some(found) = a.verify_next(store).await.unwrap() {
            return Some(found);
        }
        ctx.sleep(Duration::from_micros(500)).await;
    }
    None
}

/// Each T2 item drops its transaction before any signature check, in the spec's order, and
/// leaves the queue as it was.
#[test]
fn admission_before_verification() {
    deterministic::Runner::default().start(|ctx| async move {
        assert_eq!((NONCE_AHEAD, PER_SENDER), (64, 64));
        let (w0, w1, stranger) = (wallet(0), wallet(1), wallet(9));
        let (blocks, store) = chain(&ctx, accounts(&[wallet(0), wallet(1)], 1), Vec::new()).await;
        let g = digest(&blocks[0]);
        let mut a = admission(&ctx);

        let mut other_chain = tx(&w0, 0, g, false, false, 1);
        other_chain.chain_id = ChainId([0xc5; 32]);
        let cases = [
            (b"junk".to_vec(), Dropped::Decode),
            (other_chain.encode(), Dropped::ChainId),
            (
                tx(&w0, 0, Digest::from([7; 32]), false, false, 1).encode(),
                Dropped::Recent,
            ),
            (
                tx(&stranger, 0, g, true, false, 1).encode(),
                Dropped::NoSender,
            ),
            (tx(&w1, 1, g, false, false, 1).encode(), Dropped::NoKeys),
            (tx(&w0, 64, g, false, false, 1).encode(), Dropped::Nonce),
        ];
        for (bytes, want) in cases {
            assert_eq!(a.receive(0, &bytes, &store).await.unwrap(), Err(want));
            assert_eq!(a.queued(), 0, "{want:?}");
        }

        let valid = tx(&w0, 0, g, false, true, 1);
        assert_eq!(a.receive(0, &valid.encode(), &store).await.unwrap(), Ok(()));
        assert_eq!(
            a.receive(1, &valid.encode(), &store).await.unwrap(),
            Err(Dropped::Envelope)
        );
        // Nonces 1 … 63 fill w0's 64; a second nonce 5 is one too many.
        for nonce in 1..64 {
            let t = tx(&w0, nonce, g, false, false, 1).encode();
            assert_eq!(a.receive(0, &t, &store).await.unwrap(), Ok(()));
        }
        let extra = tx(&w0, 5, g, false, false, 2).encode();
        assert_eq!(
            a.receive(0, &extra, &store).await.unwrap(),
            Err(Dropped::SenderFull)
        );
        assert_eq!(a.queued(), 64);

        // The valid one is pooled; then a copy with other signature bytes is dropped at T2.
        let (_, id, checked) = check(&mut a, &store, &ctx).await.unwrap();
        assert_eq!(
            (id, checked),
            (
                valid.id(),
                Checked::Pooled(Inserted::Added { evicted: vec![] })
            )
        );
        let mut copy = valid.clone();
        copy.signature[3] ^= 1;
        assert_eq!(
            a.receive(0, &copy.encode(), &store).await.unwrap(),
            Err(Dropped::Verified)
        );
        // One pooled and 63 queued are w0's 64.
        let more = tx(&w0, 7, g, false, false, 3).encode();
        assert_eq!(
            a.receive(0, &more, &store).await.unwrap(),
            Err(Dropped::SenderFull)
        );
    });
}

/// T3: a peer is held to 256 and the queue to 4,096; peers are served in turn, so a peer that
/// fills its share with bad signatures cannot delay another's next transaction; 2,000 checks a
/// second; nothing that fails reaches the pool or the verified-ID cache (Review Focus 4).
#[test]
fn verification_budget() {
    deterministic::Runner::default().start(|ctx| async move {
        assert_eq!(
            (QUEUE_MAX, QUEUE_PER_PEER, CHECKS_PER_SECOND),
            (4_096, 256, 2_000)
        );
        let wallets: Vec<Wallet> = (0..65).map(wallet).collect();
        let (blocks, store) = chain(&ctx, accounts(&wallets, 0), Vec::new()).await;
        let g = digest(&blocks[0]);
        let mut a = admission(&ctx);

        // Unsigned, with supplied keys: each passes T2 and fails its signature check.
        let all: Vec<Transaction> = (0..QUEUE_MAX as u64)
            .map(|k| tx(&wallets[(k / 64) as usize], k % 64, g, true, false, 1))
            .collect();
        for t in &all[..QUEUE_PER_PEER] {
            assert_eq!(a.receive(0, &t.encode(), &store).await.unwrap(), Ok(()));
        }
        let b_first = &all[QUEUE_PER_PEER];
        assert_eq!(
            a.receive(0, &b_first.encode(), &store).await.unwrap(),
            Err(Dropped::PeerFull)
        );
        assert_eq!(
            a.receive(1, &b_first.encode(), &store).await.unwrap(),
            Ok(())
        );
        for (n, t) in all[QUEUE_PER_PEER + 1..].iter().enumerate() {
            let peer = 2 + (n / QUEUE_PER_PEER) as u16;
            assert_eq!(a.receive(peer, &t.encode(), &store).await.unwrap(), Ok(()));
        }
        assert_eq!(a.queued(), QUEUE_MAX);
        let late = tx(&wallets[64], 0, g, true, false, 1).encode();
        assert_eq!(
            a.receive(99, &late, &store).await.unwrap(),
            Err(Dropped::QueueFull)
        );

        let started = ctx.current();
        let first = a.verify_next(&store).await.unwrap().unwrap();
        let second = a.verify_next(&store).await.unwrap().unwrap();
        assert_eq!((first.0, second.0), (0, 1), "peers are served in turn");
        assert_eq!(second.1, b_first.id());
        // The burst is 2: a third check now waits for the budget (Codex 4b round 1).
        assert!(a.verify_next(&store).await.unwrap().is_none());
        // A verifier that sleeps whenever the budget is spent gets 2,000 checks a second, plus
        // at most the burst.
        let mut checks = 2;
        while ctx.current() < started + Duration::from_secs(1) {
            match a.verify_next(&store).await.unwrap() {
                Some((_, _, checked)) => {
                    assert_eq!(checked, Checked::Refused(Reason::Signature));
                    checks += 1;
                }
                None => ctx.sleep(Duration::from_micros(100)).await,
            }
        }
        let rate = CHECKS_PER_SECOND as usize;
        assert!(
            (rate - 2..=rate + CHECK_BURST as usize).contains(&checks),
            "{checks}"
        );
        assert!(a.candidates().is_empty());
        // A drop at capacity cached no envelope: the same bytes enter once there is room.
        assert_eq!(a.receive(99, &late, &store).await.unwrap(), Ok(()));
        // No ID was cached: a copy with other signature bytes is not dropped as verified.
        let mut copy = all[0].clone();
        copy.signature[0] ^= 1;
        assert_eq!(a.receive(0, &copy.encode(), &store).await.unwrap(), Ok(()));
    });
}

/// T4 through admission: a forged copy arriving first is refused and the valid one is pooled;
/// a later copy is dropped at T2; the pool keeps the original.
#[test]
fn invalid_copy_cannot_displace_valid() {
    deterministic::Runner::default().start(|ctx| async move {
        let w0 = wallet(0);
        let (blocks, store) = chain(&ctx, accounts(&[wallet(0)], 1), Vec::new()).await;
        let g = digest(&blocks[0]);
        let mut a = admission(&ctx);
        let valid = tx(&w0, 0, g, false, true, 1);
        let mut forged = valid.clone();
        forged.signature[3] ^= 1;
        assert_eq!(
            a.receive(0, &forged.encode(), &store).await.unwrap(),
            Ok(())
        );
        assert_eq!(a.receive(1, &valid.encode(), &store).await.unwrap(), Ok(()));
        let refused = check(&mut a, &store, &ctx).await.unwrap();
        assert_eq!(refused.2, Checked::Refused(Reason::Signature));
        let pooled = check(&mut a, &store, &ctx).await.unwrap();
        assert!(matches!(pooled.2, Checked::Pooled(Inserted::Added { .. })));
        let mut again = valid.clone();
        again.signature[5] ^= 1;
        assert_eq!(
            a.receive(0, &again.encode(), &store).await.unwrap(),
            Err(Dropped::Verified)
        );
        let held = a.candidates();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].signature, valid.signature);

        // Ten minutes on, the verified ID has left its cache, but the pool still holds the
        // transaction: a copy is still dropped before any check (Codex 4b round 1).
        ctx.sleep(Duration::from_secs(601)).await;
        let mut late = valid.clone();
        late.signature[7] ^= 1;
        assert_eq!(
            a.receive(0, &late.encode(), &store).await.unwrap(),
            Err(Dropped::Verified)
        );
    });
}

/// At dequeue too, a copy of a transaction the pool still holds is dropped as verified after
/// the ID's cache entry has expired, with no signature check (Codex 4b round 2).
#[test]
fn pooled_copy_dropped_at_dequeue() {
    deterministic::Runner::default().start(|ctx| async move {
        let w0 = wallet(0);
        let (blocks, store) = chain(&ctx, accounts(&[wallet(0)], 1), Vec::new()).await;
        let g = digest(&blocks[0]);
        let mut a = admission(&ctx);
        let valid = tx(&w0, 0, g, false, true, 1);
        let mut copy = valid.clone();
        copy.signature[9] ^= 1;
        assert_eq!(a.receive(0, &valid.encode(), &store).await.unwrap(), Ok(()));
        assert_eq!(a.receive(0, &copy.encode(), &store).await.unwrap(), Ok(()));
        let (_, _, pooled) = check(&mut a, &store, &ctx).await.unwrap();
        assert!(matches!(pooled, Checked::Pooled(Inserted::Added { .. })));
        ctx.sleep(Duration::from_secs(601)).await;
        let (_, _, stale) = check(&mut a, &store, &ctx).await.unwrap();
        assert_eq!(stale, Checked::Stale(Dropped::Verified));
    });
}

/// A sender's records that disagree are corruption, which stops the node: never a drop.
#[test]
fn corrupt_records_stop_the_node() {
    deterministic::Runner::default().start(|ctx| async move {
        let w0 = wallet(0);
        let mut changes = Changes::new();
        // The leaf says the keys are stored, and they are not (A1).
        let leaf = BalanceLeaf {
            balance: FUNDS,
            nonce: 0,
            has_keys: true,
        };
        changes.insert(leaf_key(&w0.address), Some(leaf.encode()));
        let (blocks, store) = chain(&ctx, changes, Vec::new()).await;
        let g = digest(&blocks[0]);
        let mut a = admission(&ctx);
        let t = tx(&w0, 0, g, false, true, 1);
        assert!(matches!(
            a.receive(0, &t.encode(), &store).await,
            Err(kestrel_execution::store::Error::Corrupt(_))
        ));
    });
}

/// A queued transaction is checked again against the published tip when it leaves the queue:
/// after a commit passes its nonce, or the tip moves its `recent` out of the window, it is
/// dropped with no signature check (Review Focus 2).
#[test]
fn recheck_on_leaving_the_queue() {
    deterministic::Runner::default().start(|ctx| async move {
        let w0 = wallet(0);
        let mut nonce_one = Changes::new();
        let leaf = BalanceLeaf {
            balance: FUNDS,
            nonce: 1,
            has_keys: true,
        };
        nonce_one.insert(leaf_key(&w0.address), Some(leaf.encode()));
        // Block 1 moves w0's nonce to 1; blocks 2 … 600 are empty, 1,000 ms apart.
        let mut more = vec![nonce_one];
        more.extend((2..=600).map(|_| Changes::new()));
        let (blocks, store) = chain(&ctx, accounts(&[wallet(0)], 1), more).await;
        let g = digest(&blocks[0]);
        let mut a = admission(&ctx);

        // Unsigned: a signature check would refuse it, so `Stale` shows none ran.
        let first = tx(&w0, 0, g, false, false, 1);
        assert_eq!(a.receive(0, &first.encode(), &store).await.unwrap(), Ok(()));
        let store = extend(store, &blocks[1..=1]).await;
        a.committed([&w0.address], &store).await.unwrap();
        let (_, _, checked) = check(&mut a, &store, &ctx).await.unwrap();
        assert_eq!(checked, Checked::Stale(Dropped::Nonce));

        // At height 599 (599,000 ms) a block on the tip is at 599,050 ms: genesis is in its
        // window. At height 600 it is not.
        let store = extend(store, &blocks[2..=599]).await;
        let next = tx(&w0, 1, g, false, false, 1);
        assert_eq!(a.receive(0, &next.encode(), &store).await.unwrap(), Ok(()));
        let store = extend(store, &blocks[600..=600]).await;
        let (_, _, checked) = check(&mut a, &store, &ctx).await.unwrap();
        assert_eq!(checked, Checked::Stale(Dropped::Recent));
        let late = tx(&w0, 1, g, false, false, 2);
        assert_eq!(
            a.receive(0, &late.encode(), &store).await.unwrap(),
            Err(Dropped::Recent)
        );
    });
}

/// A sender's nonces arriving out of order are each admitted within the 64 ahead, all pooled,
/// and offered to the builder in nonce order (Review Focus 1).
#[test]
fn out_of_order_nonces_admitted() {
    deterministic::Runner::default().start(|ctx| async move {
        let w0 = wallet(0);
        let (blocks, store) = chain(&ctx, accounts(&[wallet(0)], 1), Vec::new()).await;
        let g = digest(&blocks[0]);
        let mut a = admission(&ctx);
        for nonce in [5, 0, 1, 2, 3, 4] {
            let t = tx(&w0, nonce, g, false, true, 1);
            assert_eq!(a.receive(0, &t.encode(), &store).await.unwrap(), Ok(()));
        }
        while let Some((_, _, checked)) = check(&mut a, &store, &ctx).await {
            assert!(matches!(checked, Checked::Pooled(Inserted::Added { .. })));
        }
        let held = a.candidates();
        let nonces: Vec<u64> = Order::new(held.iter().map(|t| t.as_ref()))
            .map(|t| t.nonce)
            .collect();
        assert_eq!(nonces, [0, 1, 2, 3, 4, 5]);
    });
}
