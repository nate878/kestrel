//! Transfer validity (execution spec V1, V3–V6): each rule's named cases on a small funded
//! state.

use super::execute::{Invalid, Reason};
use super::fixtures::*;
use kestrel_crypto::composite::SIGNATURE_LEN;
use kestrel_crypto::context::ChainId;
use kestrel_protocol::tx::{Keys, Transaction, TxError};

/// V1: another type does not decode; another chain's transaction is invalid.
#[test]
fn refuses_other_chain_and_reserved_types() {
    run(|ctx| async move {
        let s = state(&ctx, "v1").await;
        let (w, to) = (wallet(0), wallet(1).address);
        let mut bytes = tx(&w, 0, to, 5, 0, true).encode();
        for t in [0x0000u16, 0x0002] {
            bytes[33..35].copy_from_slice(&t.to_be_bytes());
            assert_eq!(Transaction::decode(&bytes), Err(TxError::Type(t)));
        }
        let mut other = tx(&w, 0, to, 5, 0, true);
        other.chain_id = ChainId([0xc5; 32]);
        sign(&w, &mut other);
        let invalid = refused(exec(&s, &[other]).await);
        assert_eq!(
            invalid,
            Invalid {
                index: 0,
                reason: Reason::ChainId
            }
        );
    });
}

/// V3: the nonce must be the sender's, in the running state, and a sender must exist.
#[test]
fn nonce_must_match() {
    run(|ctx| async move {
        let s = state(&ctx, "v3").await;
        let (w, to) = (wallet(0), wallet(1).address);
        let ahead = refused(exec(&s, &[tx(&w, 1, to, 5, 0, true)]).await);
        assert_eq!(ahead.reason, Reason::Nonce { expected: 0 });
        let first = tx(&w, 0, to, 5, 0, true);
        let again = refused(exec(&s, &[first.clone(), first.clone()]).await);
        assert_eq!(
            again,
            Invalid {
                index: 1,
                reason: Reason::Nonce { expected: 1 }
            }
        );
        assert!(exec(&s, &[first, tx(&w, 1, to, 5, 0, false)]).await.is_ok());
        let stranger = wallet(9);
        let none = refused(exec(&s, &[tx(&stranger, 0, to, 5, 0, true)]).await);
        assert_eq!(none.reason, Reason::NoSender);
    });
}

/// V3: a sender at nonce 2⁶⁴ − 1 cannot send.
#[test]
fn nonce_overflow_refused() {
    run(|ctx| async move {
        let w = wallet(0);
        let s = state_with(&ctx, "max", &[(w.address, leaf(FUNDS, u64::MAX))]).await;
        let invalid = refused(exec(&s, &[tx(&w, u64::MAX, fresh(1), 5, 0, true)]).await);
        assert_eq!(invalid.reason, Reason::NonceExhausted);
    });
}

/// V3: a transaction in a block is refused in a later block, staged or applied.
#[test]
fn no_double_spend_across_blocks() {
    run(|ctx| async move {
        let s = state(&ctx, "spend").await;
        let t = tx(&wallet(0), 0, wallet(1).address, 5, 0, true);
        let first = exec(&s, std::slice::from_ref(&t)).await.unwrap();
        let batch = s.stage(None, &first.changes).await.unwrap();
        let staged = refused(exec_to(&s, Some(&batch), std::slice::from_ref(&t), &payout()).await);
        assert_eq!(staged.reason, Reason::Nonce { expected: 1 });
        let s = s.apply(batch).await.unwrap();
        let applied = refused(exec(&s, &[t]).await);
        assert_eq!(applied.reason, Reason::Nonce { expected: 1 });
    });
}

/// V4: a first send carries keys that decode and hash to the sender.
#[test]
fn first_send_keys_must_hash_to_sender() {
    run(|ctx| async move {
        let s = state(&ctx, "v4").await;
        let (w, to) = (wallet(0), wallet(1).address);
        let missing = refused(exec(&s, &[tx(&w, 0, to, 5, 0, false)]).await);
        assert_eq!(missing.reason, Reason::KeysMissing);
        let mut theirs = tx(&w, 0, to, 5, 0, true);
        theirs.keys = Some(Keys {
            public_key: *wallet(1).key.public_key().as_bytes(),
            recovery: w.recovery,
        });
        sign(&w, &mut theirs);
        assert_eq!(
            refused(exec(&s, &[theirs]).await).reason,
            Reason::KeysNotSender
        );
        let mut broken = tx(&w, 0, to, 5, 0, true);
        if let Some(keys) = &mut broken.keys {
            // The Ed25519 half becomes the identity point, which never decodes.
            keys.public_key[1_312..].fill(0);
            keys.public_key[1_312] = 1;
        }
        sign(&w, &mut broken);
        assert_eq!(
            refused(exec(&s, &[broken]).await).reason,
            Reason::KeyInvalid
        );
    });
}

/// V4: once keys are stored, supplying them again is refused, in the same block or a later one.
#[test]
fn keys_only_once() {
    run(|ctx| async move {
        let s = state(&ctx, "once").await;
        let (w, to) = (wallet(0), wallet(1).address);
        let first = tx(&w, 0, to, 5, 0, true);
        let twice = refused(exec(&s, &[first.clone(), tx(&w, 1, to, 5, 0, true)]).await);
        assert_eq!(
            twice,
            Invalid {
                index: 1,
                reason: Reason::KeysStored
            }
        );
        let ex = exec(&s, std::slice::from_ref(&first)).await.unwrap();
        let batch = s.stage(None, &ex.changes).await.unwrap();
        let later = exec_to(&s, Some(&batch), &[tx(&w, 1, to, 5, 0, true)], &payout()).await;
        assert_eq!(refused(later).reason, Reason::KeysStored);
        let plain = exec_to(&s, Some(&batch), &[tx(&w, 1, to, 5, 0, false)], &payout()).await;
        assert!(plain.is_ok());
    });
}

/// V5: a signature with either half altered, or by another key, is refused.
#[test]
fn bad_signature_refused() {
    run(|ctx| async move {
        let s = state(&ctx, "v5").await;
        let (w, to) = (wallet(0), wallet(1).address);
        for at in [0, SIGNATURE_LEN - 1] {
            let mut t = tx(&w, 0, to, 5, 0, true);
            t.signature[at] ^= 1;
            assert_eq!(
                refused(exec(&s, &[t]).await).reason,
                Reason::Signature,
                "byte {at}"
            );
        }
        let mut forged = tx(&w, 0, to, 5, 0, true);
        sign(&wallet(1), &mut forged);
        assert_eq!(refused(exec(&s, &[forged]).await).reason, Reason::Signature);
    });
}

/// V6: `max_fee_per_byte` below the chain's rate is refused; at the rate it is valid.
#[test]
fn fee_cap_below_rate_refused() {
    run(|ctx| async move {
        let s = state(&ctx, "cap").await;
        let w = wallet(0);
        let mut low = tx(&w, 0, wallet(1).address, 5, 0, true);
        low.max_fee_per_byte = PARAMS.fee_per_byte - 1;
        sign(&w, &mut low);
        let invalid = refused(exec(&s, &[low]).await);
        assert_eq!(invalid.reason, Reason::FeeCap { max: 999 });
        assert!(
            exec(&s, &[tx(&w, 0, wallet(1).address, 5, 0, true)])
                .await
                .is_ok()
        );
    });
}

/// V6: amount plus cost may equal the balance, never exceed it.
#[test]
fn cannot_overspend() {
    run(|ctx| async move {
        let s = state(&ctx, "spend").await;
        let (w, to) = (wallet(0), wallet(1).address);
        let over = refused(exec(&s, &[tx(&w, 0, to, FUNDS - FIRST + 1, 0, true)]).await);
        assert_eq!(
            over.reason,
            Reason::Insufficient {
                balance: FUNDS,
                needed: FUNDS + 1
            }
        );
        let all = exec(&s, &[tx(&w, 0, to, FUNDS - FIRST, 0, true)])
            .await
            .unwrap();
        assert_eq!(balance(&s, Some(&all), &w.address).await, 0);
    });
}

/// V6 and E3: every overflow is refused: amount plus cost, the cost itself, the recipient's
/// balance, and the payout's balance after the tips (the block's own index).
#[test]
fn overflow_refused() {
    run(|ctx| async move {
        let (w, rich) = (wallet(0), wallet(1));
        let s = state_with(
            &ctx,
            "over",
            &[
                (w.address, leaf(FUNDS, 0)),
                (rich.address, leaf(u64::MAX - 5, 0)),
                (payout(), leaf(u64::MAX, 0)),
            ],
        )
        .await;
        let cases = [
            tx(&w, 0, fresh(1), u64::MAX, 0, true),
            tx(&w, 0, fresh(1), 5, u64::MAX, true),
            tx(&w, 0, rich.address, 6, 0, true),
        ];
        for (n, t) in cases.into_iter().enumerate() {
            assert_eq!(
                refused(exec(&s, &[t]).await).reason,
                Reason::Overflow,
                "case {n}"
            );
        }
        let tipped = [tx(&w, 0, fresh(1), 5, 1, true)];
        let payout_full = refused(exec(&s, &tipped).await);
        assert_eq!(
            payout_full,
            Invalid {
                index: 1,
                reason: Reason::Overflow
            }
        );
    });
}
