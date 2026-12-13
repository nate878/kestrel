//! Wallet-trust S1 and B1 for state proofs: each verifies only for its account, against the
//! `state_root` scheme 1 binds its root to, and decoding is exact and bounded.

use super::fixtures::*;
use super::state::{BODY_MAX, Body, HEAD_BYTES};
use super::{Error, StateProof};
use commonware_codec::Encode as _;
use commonware_cryptography::sha256::Digest;
use commonware_runtime::Supervisor as _;
use kestrel_execution::state::{AbsentProof, Record, VALUE_MAX, record_key};
use kestrel_protocol::state::scheme1;

/// Present, absent between neighbours, absent beside the only key (cyclic span) and absent in
/// an empty database: each round-trips and verifies to the stored value or to absence.
#[test]
fn state_proof_round_trips_and_verifies() {
    run(|ctx| async move {
        let cases: [(&[u64], u64, Option<u64>); 4] = [
            (&[0, 1, 2, 3, 4, 5], 3, Some(3)),
            (&[0, 1, 2, 3, 4, 5], 9, None),
            (&[0], 9, None),
            (&[], 9, None),
        ];
        for (n, (ids, account, expect)) in cases.into_iter().enumerate() {
            let (proof, state_root) =
                state_proof(ctx.child("c"), &format!("rt{n}"), ids, account).await;
            let bytes = proof.encode().unwrap();
            let back = StateProof::decode(&bytes).unwrap();
            assert_eq!(back, proof, "case {n}");
            assert_eq!(
                back.verify(&state_root, &key(account)),
                Ok(expect.map(value)),
                "case {n}"
            );
        }
    });
}

/// S1's refusals: another account, another root, a root without scheme 1, and a changed value.
#[test]
fn state_proof_refusals() {
    run(|ctx| async move {
        let (proof, state_root) = state_proof(ctx.child("a"), "rf", &[0, 1, 2], 1).await;
        assert_eq!(
            proof.clone().verify(&state_root, &key(2)),
            Err(Error::Account)
        );
        let other = Digest::from(h("other", 0));
        assert_eq!(proof.clone().verify(&other, &key(1)), Err(Error::StateRoot));
        // The bare QMDB root is not a state_root: scheme 1 must bind it.
        assert_eq!(
            proof.clone().verify(&proof.qmdb_root.clone(), &key(1)),
            Err(Error::StateRoot)
        );
        let mut tampered = proof.clone();
        let Body::Present { value, .. } = &mut tampered.body else {
            unreachable!()
        };
        value[0] ^= 1;
        assert_eq!(tampered.verify(&state_root, &key(1)), Err(Error::Proof));

        // An absence proof is refused for a key that is present.
        let (absent, root) = state_proof(ctx.child("b"), "rf2", &[0, 1, 2], 7).await;
        let mut claim = absent.clone();
        claim.account = key(1);
        assert_eq!(claim.verify(&root, &key(1)), Err(Error::Proof));
    });
}

/// A value under the account hash itself, or under the account's key-record key, is not the
/// account's balance: the proof must be for the tagged balance key (execution spec A2), so a
/// proof for either other key is refused.
#[test]
fn untagged_key_is_refused() {
    run(|ctx| async move {
        let other = [key(1), record_key(Record::Keys, &key(1))];
        let changes = other.iter().map(|k| (k.clone(), Some(value(1)))).collect();
        let s = state_with(ctx, "raw", &changes).await;
        let root = s.root();
        for k in &other {
            let (proof, value) = s.prove_present(k).await.unwrap();
            let claim = StateProof {
                account: key(1),
                qmdb_root: root,
                body: Body::Present { value, proof },
            };
            assert_eq!(claim.verify(&scheme1(&root), &key(1)), Err(Error::Proof));
        }
    });
}

/// Decoding refuses another format or scheme, an unknown kind, a short or long body, and
/// trailing bytes.
#[test]
fn state_proof_decode_is_exact() {
    run(|ctx| async move {
        let (proof, _) = state_proof(ctx.child("a"), "ex", &[0, 1, 2], 1).await;
        let good = proof.encode().unwrap();
        let with = |at: usize, byte: u8| {
            let mut b = good.clone();
            b[at] = byte;
            StateProof::decode(&b)
        };
        assert_eq!(with(0, 0x02), Err(Error::Malformed("format")));
        assert_eq!(with(2, 0x02), Err(Error::Scheme(2)));
        assert_eq!(with(3, 2), Err(Error::Malformed("kind")));
        assert!(matches!(with(3, 1), Err(Error::Malformed(_))));
        let mut long = good.clone();
        long.push(0);
        assert_eq!(
            StateProof::decode(&long),
            Err(Error::Malformed("trailing bytes"))
        );
        let short = &good[..good.len() - 1];
        assert_eq!(StateProof::decode(short), Err(Error::Malformed("body")));
        let mut body_short = good.clone();
        body_short.truncate(good.len() - 1);
        let len = (good.len() - HEAD_BYTES - 1) as u32;
        body_short[68..72].copy_from_slice(&len.to_be_bytes());
        assert_eq!(
            StateProof::decode(&body_short),
            Err(Error::Malformed("state proof body"))
        );
        assert_eq!(StateProof::decode(&[]), Err(Error::Malformed("format")));
    });
}

/// B1 (`oversized_inputs_rejected_early`): an input past the bound is refused before any field
/// is read, a body_len past it before the body is taken, and values and branches past theirs.
#[test]
fn oversized_inputs_rejected_early() {
    let max = HEAD_BYTES + BODY_MAX;
    assert_eq!(
        StateProof::decode(&vec![0xff; max + 1]),
        Err(Error::TooLarge {
            what: "state proof",
            len: max + 1,
            max
        })
    );
    let mut head = vec![0x01, 0x00, 0x01, 0x00];
    head.extend_from_slice(&[0; 64]);
    head.extend_from_slice(&((BODY_MAX + 1) as u32).to_be_bytes());
    assert_eq!(
        StateProof::decode(&head),
        Err(Error::TooLarge {
            what: "state proof body",
            len: BODY_MAX + 1,
            max: BODY_MAX
        })
    );
    run(|ctx| async move {
        let (proof, _) = state_proof(ctx.child("a"), "ov", &[0, 1, 2], 1).await;
        // value_len past VALUE_MAX.
        let mut b = proof.encode().unwrap();
        b[HEAD_BYTES..HEAD_BYTES + 4].copy_from_slice(&((VALUE_MAX + 1) as u32).to_be_bytes());
        assert_eq!(StateProof::decode(&b), Err(Error::Malformed("value_len")));
        // An embedded range proof with 123 digests is refused by the codec bound.
        let Body::Present { value, proof: p } = &proof.body else {
            unreachable!()
        };
        let mut big = p.clone();
        big.proof.range_proof.proof.digests = vec![Digest::from([7; 32]); 123];
        let mut body = (value.len() as u32).to_be_bytes().to_vec();
        body.extend_from_slice(value);
        body.extend_from_slice(&big.encode());
        let mut b = proof.encode().unwrap()[..68].to_vec();
        b.extend_from_slice(&(body.len() as u32).to_be_bytes());
        b.extend_from_slice(&body);
        assert_eq!(
            StateProof::decode(&b),
            Err(Error::Malformed("state proof body"))
        );
        // Encoding refuses a value the decoder would refuse.
        let mut huge = proof.clone();
        huge.body = Body::Present {
            value: vec![1; VALUE_MAX + 1],
            proof: p.clone(),
        };
        assert!(matches!(huge.encode(), Err(Error::TooLarge { .. })));
    });
}

/// The largest value round-trips within the body bound.
#[test]
fn largest_value_round_trips() {
    run(|ctx| async move {
        let (mut proof, _) = state_proof(ctx.child("a"), "lg", &[0, 1, 2], 1).await;
        let Body::Present { value, .. } = &mut proof.body else {
            unreachable!()
        };
        *value = vec![9; VALUE_MAX];
        let bytes = proof.encode().unwrap();
        assert!(bytes.len() <= HEAD_BYTES + BODY_MAX);
        assert_eq!(StateProof::decode(&bytes).unwrap(), proof);
    });
}

/// `encode` refuses what `decode` would refuse, in both body variants (Codex round 1 on PR
/// 3a): an embedded branch past 122 digests, and a value outside 1–4,096 bytes in an absence
/// proof's neighbour or commit.
#[test]
fn encode_refuses_embedded_fields_past_b1() {
    run(|ctx| async move {
        let branch = Error::TooLarge {
            what: "state proof branch",
            len: 123,
            max: 122,
        };
        let long = vec![Digest::from([7; 32]); 123];
        let (mut present, _) = state_proof(ctx.child("p"), "e_present", &[0, 1, 2], 1).await;
        if let Body::Present { proof, .. } = &mut present.body {
            proof.proof.range_proof.proof.digests = long.clone();
        }
        assert_eq!(present.encode(), Err(branch.clone()));

        let (between, _) = state_proof(ctx.child("b"), "e_between", &[0, 1, 2], 9).await;
        let Body::Absent(AbsentProof::KeyValue(..)) = &between.body else {
            unreachable!()
        };
        let with = |f: &dyn Fn(&mut AbsentProof)| {
            let mut p = between.clone();
            if let Body::Absent(a) = &mut p.body {
                f(a);
            }
            p.encode()
        };
        assert_eq!(
            with(&|a| if let AbsentProof::KeyValue(op, _) = a {
                op.range_proof.proof.digests = long.clone();
            }),
            Err(branch.clone())
        );
        assert_eq!(
            with(&|a| if let AbsentProof::KeyValue(_, u) = a {
                u.value = vec![1; VALUE_MAX + 1];
            }),
            Err(Error::TooLarge {
                what: "value",
                len: VALUE_MAX + 1,
                max: VALUE_MAX
            })
        );
        assert_eq!(
            with(&|a| if let AbsentProof::KeyValue(_, u) = a {
                u.value = Vec::new();
            }),
            Err(Error::Malformed("value"))
        );

        let (empty, _) = state_proof(ctx.child("e"), "e_empty", &[], 9).await;
        let Body::Absent(AbsentProof::Commit(op, _)) = &empty.body else {
            unreachable!()
        };
        let mut p = empty.clone();
        p.body = Body::Absent(AbsentProof::Commit(op.clone(), Some(Vec::new())));
        assert_eq!(p.encode(), Err(Error::Malformed("value")));
        let mut op = op.clone();
        op.range_proof.proof.digests = long;
        p.body = Body::Absent(AbsentProof::Commit(op, None));
        assert_eq!(p.encode(), Err(branch));
    });
}
