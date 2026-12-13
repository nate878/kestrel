//! Transfer effects, fees and receipts (execution spec E1–E5, F1), and Review Focus 2.

use super::execute::{Params, Reason, cost};
use super::fixtures::*;
use super::records::{BalanceLeaf, key_record_key, leaf_key};
use crate::state::Key;
use commonware_cryptography::{Hasher as _, Sha256};
use kestrel_crypto::address::Address;

/// E1: the sender pays amount plus cost, its nonce rises, and its keys are stored; the
/// receipt carries every field.
#[test]
fn transfer_effects() {
    run(|ctx| async move {
        let s = state(&ctx, "e1").await;
        let (w, to) = (wallet(0), wallet(1).address);
        let t = tx(&w, 0, to, 500, 3, true);
        let ex = exec(&s, std::slice::from_ref(&t)).await.unwrap();
        let sender = read(&s, Some(&ex), &w.address).await.unwrap();
        assert_eq!(sender.leaf.balance, FUNDS - 500 - FIRST - 3);
        assert_eq!(sender.leaf.nonce, 1);
        assert!(sender.leaf.has_keys);
        assert_eq!(
            sender.keys.unwrap().public_key,
            *w.key.public_key().as_bytes()
        );
        let r = &ex.receipts[0];
        assert_eq!(r[0], 1);
        assert_eq!(&r[1..33], &t.id());
        assert_eq!(r[33], 0);
        assert_eq!(&r[34..36], &[0, 1]);
        assert_eq!(sender_of(r), w.address.hash());
        assert_eq!(u64_at(r, 68), 0);
        assert_eq!(fee_of(r), FIRST + 3);
        assert_eq!(recipient_of(r), to.hash());
        assert_eq!(u64_at(r, 116), 500);
        assert_eq!(u64_at(r, 124), 42);
    });
}

/// E2 and F1: a new recipient's leaf is created with nonce 0 and no keys, and the sender pays
/// the creation fee; an existing recipient costs none.
#[test]
fn creates_recipient() {
    run(|ctx| async move {
        let s = state(&ctx, "e2").await;
        let w = wallet(0);
        let ex = exec(&s, &[tx(&w, 0, fresh(1), 500, 0, true)])
            .await
            .unwrap();
        let created = read(&s, Some(&ex), &fresh(1)).await.unwrap();
        assert_eq!(created.leaf, leaf(500, 0));
        assert!(created.keys.is_none());
        assert_eq!(fee_of(&ex.receipts[0]), FIRST + PARAMS.creation_fee);
        let ex = exec(&s, &[tx(&w, 0, wallet(1).address, 500, 0, true)])
            .await
            .unwrap();
        assert_eq!(fee_of(&ex.receipts[0]), FIRST);
        assert_eq!(
            balance(&s, Some(&ex), &wallet(1).address).await,
            FUNDS + 500
        );
    });
}

/// E2: a transfer to oneself changes only the fee and the nonce.
#[test]
fn self_transfer() {
    run(|ctx| async move {
        let s = state(&ctx, "self").await;
        let w = wallet(0);
        let ex = exec(&s, &[tx(&w, 0, w.address, 500, 0, true)])
            .await
            .unwrap();
        let after = read(&s, Some(&ex), &w.address).await.unwrap();
        assert_eq!(after.leaf.balance, FUNDS - FIRST);
        assert_eq!(after.leaf.nonce, 1);
        assert!(after.leaf.has_keys && after.keys.is_some());
    });
}

/// E3: the byte, signature and creation fees are burned, and the tips are credited once to the
/// payout, whose receipt comes last.
#[test]
fn fees_burned_tip_paid() {
    run(|ctx| async move {
        let s = state(&ctx, "e3").await;
        let (a, b) = (wallet(0), wallet(1));
        let txs = [
            tx(&a, 0, fresh(1), 100, 5, true),
            tx(&b, 0, a.address, 200, 7, true),
        ];
        let ex = exec(&s, &txs).await.unwrap();
        let accounts = [a.address, b.address, fresh(1), payout()];
        let mut supply = [0u64; 2];
        for (i, after) in [None, Some(&ex)].into_iter().enumerate() {
            for acc in &accounts {
                supply[i] += balance(&s, after, acc).await;
            }
        }
        let burned = 2 * FIRST + PARAMS.creation_fee;
        assert_eq!(supply[0] - supply[1], burned);
        assert_eq!(balance(&s, Some(&ex), &payout()).await, 12);
        let tip = ex.receipts.last().unwrap();
        assert_eq!(ex.receipts.len(), 3);
        assert_eq!(
            &tip[1..33],
            &Sha256::hash(&[b"KESTREL-TIPS".as_slice(), &HEIGHT.to_be_bytes()]).0
        );
        assert_eq!(&tip[33..36], &[0, 0, 0]);
        assert_eq!(sender_of(tip), &[0; 32]);
        assert_eq!((u64_at(tip, 68), fee_of(tip)), (0, 0));
        assert_eq!(recipient_of(tip), payout().hash());
        assert_eq!((u64_at(tip, 116), u64_at(tip, 124)), (12, 0));
        let untipped = exec(&s, &[tx(&a, 0, fresh(1), 100, 0, true)])
            .await
            .unwrap();
        assert_eq!(untipped.receipts.len(), 1);
        // The tips are credited after the last transaction: a payout cannot spend in its block
        // what the tips before would have covered.
        let txs = [
            tx(&b, 0, fresh(1), 100, 5, true),
            tx(
                &a,
                0,
                fresh(2),
                FUNDS - FIRST - PARAMS.creation_fee + 1,
                0,
                true,
            ),
        ];
        let invalid = exec_to(&s, None, &txs, &a.address).await.unwrap_err();
        assert_eq!(invalid.index, 1);
        assert!(matches!(invalid.reason, Reason::Insufficient { .. }));
    });
}

/// E4 (wallet-trust H5): the receipts account exactly for every balance change, and the tip
/// receipt comes last, when sender, recipient and payout coincide.
#[test]
fn receipts_name_every_balance_change() {
    run(|ctx| async move {
        let s = state(&ctx, "e4").await;
        let (a, b) = (wallet(0), wallet(1));
        let blocks = [
            // A self-transfer that tips its sender as the leader's payout.
            (vec![tx(&a, 0, a.address, 10, 3, true)], a.address),
            // A recipient that is the payout, and a sender that is too.
            (
                vec![
                    tx(&b, 0, a.address, 10, 3, true),
                    tx(&a, 0, b.address, 10, 4, true),
                ],
                a.address,
            ),
            (vec![tx(&a, 0, fresh(1), 10, 0, true)], payout()),
        ];
        let accounts = [a.address, b.address, fresh(1), payout()];
        for (n, (txs, to)) in blocks.into_iter().enumerate() {
            let ex = exec_to(&s, None, &txs, &to).await.unwrap();
            let tipped = txs.iter().any(|t| t.tip > 0);
            let last_is_tip = ex.receipts.last().map(|r| r[34..36] == [0, 0]);
            assert_eq!(last_is_tip, Some(tipped), "block {n}");
            // Each receipt moves `amount` from its sender, who also pays `fee_paid`, to its
            // recipient; the account's balance change is exactly their sum.
            for acc in &accounts {
                let mut named = 0i128;
                for r in &ex.receipts {
                    let amount = i128::from(u64_at(r, 116));
                    if sender_of(r) == acc.hash() {
                        named -= amount + i128::from(fee_of(r));
                    }
                    if recipient_of(r) == acc.hash() {
                        named += amount;
                    }
                }
                let before = i128::from(balance(&s, None, acc).await);
                let after = i128::from(balance(&s, Some(&ex), acc).await);
                assert_eq!(named, after - before, "block {n}: {acc:?}");
            }
        }
    });
}

/// E5: the changes hold each touched key once, with its final value.
#[test]
fn changes_are_final_values() {
    run(|ctx| async move {
        let s = state(&ctx, "e5").await;
        let (a, to) = (wallet(0), wallet(1).address);
        let txs = [tx(&a, 0, to, 10, 1, true), tx(&a, 1, to, 20, 2, false)];
        let ex = exec(&s, &txs).await.unwrap();
        let keys = [
            leaf_key(&a.address),
            key_record_key(&a.address),
            leaf_key(&to),
            leaf_key(&payout()),
        ];
        assert_eq!(ex.changes.keys().cloned().collect::<Vec<_>>(), {
            let mut k = keys.to_vec();
            k.sort();
            k
        });
        let final_leaf = ex.changes[&leaf_key(&a.address)].as_deref().unwrap();
        let sender = BalanceLeaf::decode(final_leaf).unwrap();
        assert_eq!(
            (sender.nonce, sender.balance),
            (2, FUNDS - 30 - FIRST - PLAIN - 3)
        );
        let recipient = BalanceLeaf::decode(ex.changes[&leaf_key(&to)].as_deref().unwrap());
        assert_eq!(recipient.unwrap().balance, FUNDS + 30);
    });
}

/// F1: `tx_len × fee_per_byte + sig_fee + tip`, plus `creation_fee` for a new recipient;
/// `None` on overflow.
#[test]
fn cost_formula() {
    let w = wallet(0);
    let plain = tx(&w, 1, fresh(1), 5, 9, false);
    assert_eq!(cost(&PARAMS, &plain, false), Some(PLAIN + 9));
    assert_eq!(cost(&PARAMS, &plain, true), Some(PLAIN + 9 + 30_000_000));
    let first = tx(&w, 0, fresh(1), 5, 0, true);
    let len = first.encoded_len() as u64;
    assert_eq!(cost(&PARAMS, &first, false), Some(len * 1_000 + 100_000));
    assert_eq!(len * 1_000 + 100_000, FIRST);
    let huge = Params {
        fee_per_byte: u64::MAX,
        ..PARAMS
    };
    assert_eq!(cost(&huge, &plain, false), None);
}

/// Review Focus 2: two transfers in one block to the same new account pay the creation fee
/// once.
#[test]
fn creation_fee_once_per_account() {
    run(|ctx| async move {
        let s = state(&ctx, "once-fee").await;
        let (a, b) = (wallet(0), wallet(1));
        let txs = [
            tx(&a, 0, fresh(1), 10, 0, true),
            tx(&b, 0, fresh(1), 20, 0, true),
        ];
        let ex = exec(&s, &txs).await.unwrap();
        assert_eq!(fee_of(&ex.receipts[0]), FIRST + PARAMS.creation_fee);
        assert_eq!(fee_of(&ex.receipts[1]), FIRST);
        assert_eq!(balance(&s, Some(&ex), &fresh(1)).await, 30);
    });
}

/// A2: every key a block writes is a tagged key of an account it touches, derived here apart
/// from the ledger's helpers: a first send's leaf and key record, a new recipient and the
/// payout.
#[test]
fn every_state_key_is_tagged() {
    run(|ctx| async move {
        let s = state(&ctx, "a2").await;
        let a = wallet(0);
        let ex = exec(&s, &[tx(&a, 0, fresh(1), 10, 2, true)]).await.unwrap();
        let tagged = |tag: &[u8], acc: &Address| Key::new(Sha256::hash(&[tag, acc.hash()]).0);
        let mut expected = vec![
            tagged(b"KESTREL-BALANCE", &a.address),
            tagged(b"KESTREL-KEYS", &a.address),
            tagged(b"KESTREL-BALANCE", &fresh(1)),
            tagged(b"KESTREL-BALANCE", &payout()),
        ];
        expected.sort();
        assert_eq!(ex.changes.keys().cloned().collect::<Vec<_>>(), expected);
    });
}
