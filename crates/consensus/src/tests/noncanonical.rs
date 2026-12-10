//! V4: every case in the crypto spec's `noncanonical-reject.json`, carried onto a vote.
//!
//! The fixtures sign a fixed message, not a vote, so they cannot reach the scheme as they are.
//! Each case is rebuilt here with the fixture's own key (seed 0x21) over a vote's M under
//! ctx(vote, chain_id), using the fixture's recipe. The honest signature under the same key,
//! message and context is the control: it verifies, so only the named encoding check can be
//! what rejects the case.

use commonware_cryptography::certificate::Scheme as _;
use commonware_parallel::Sequential;
use commonware_utils::ordered::Quorum as _;
use curve25519_dalek_ng::scalar::Scalar;
use sha2::{Digest as _, Sha512};

use super::*;

type D = Sha256Digest;

const FIXTURE_SEED: [u8; 64] = [0x21; 64];
const MLDSA_PK: usize = 1312;
const MLDSA_SIG: usize = 2420;
const OMEGA: usize = 80;
/// L, little-endian.
const L: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
];

fn fixture_key() -> CompositeSigningKey {
    CompositeSigningKey::from_bytes(&FIXTURE_SEED, CompositePurpose::ValidatorConsensus).unwrap()
}

/// RFC 10073 M': Prefix ‖ Label ‖ len(ctx) ‖ ctx ‖ SHA-512(M). Both halves sign it.
fn m_prime(ctx: &CompositeContext, msg: &[u8]) -> Vec<u8> {
    let mut mp = b"CompositeAlgorithmSignatures2025COMPSIG-MLDSA44-Ed25519-SHA512".to_vec();
    mp.push(ctx.as_bytes().len() as u8);
    mp.extend_from_slice(ctx.as_bytes());
    mp.extend_from_slice(&Sha512::digest(msg));
    mp
}

/// The Ed25519 secret scalar for an RFC 8032 seed.
fn ed_scalar(seed: &[u8]) -> Scalar {
    let h = Sha512::digest(seed);
    let mut a = [0u8; 32];
    a.copy_from_slice(&h[..32]);
    a[0] &= 248;
    a[31] &= 127;
    a[31] |= 64;
    Scalar::from_bytes_mod_order(a)
}

/// k = SHA-512(R ‖ A ‖ M') mod L.
fn ed_challenge(r: &[u8], a: &[u8], m: &[u8]) -> Scalar {
    let mut wide = [0u8; 64];
    wide.copy_from_slice(
        &Sha512::new()
            .chain_update(r)
            .chain_update(a)
            .chain_update(m)
            .finalize(),
    );
    Scalar::from_bytes_mod_order_wide(&wide)
}

fn identity_y_plus_p() -> [u8; 32] {
    let mut b = [0xffu8; 32];
    b[0] = 0xee;
    b[31] = 0x7f;
    b
}

fn identity_sign_bit() -> [u8; 32] {
    let mut b = [0u8; 32];
    b[0] = 1;
    b[31] = 0x80;
    b
}

fn add_le(a: &[u8], b: &[u8; 32]) -> [u8; 32] {
    let mut out = [0u8; 32];
    let mut carry = 0u16;
    for i in 0..32 {
        let s = u16::from(a[i]) + u16::from(b[i]) + carry;
        out[i] = s as u8;
        carry = s >> 8;
    }
    out
}

/// The fixture's recipe for `name`, applied to the honest vote signature over `mp`. `None` for
/// the key cases, which never get as far as a signature.
fn rebuild(name: &str, honest: &[u8; 2484], mp: &[u8]) -> Option<[u8; 2484]> {
    let mut sig = *honest;
    let (ml, ed) = sig.split_at_mut(MLDSA_SIG);
    let fixture_pk = fixture_key().public_key();
    let a_bytes = &fixture_pk.as_bytes()[MLDSA_PK..];
    let hint = 32 + 2304;
    let cuts: Vec<usize> = honest[hint + OMEGA..MLDSA_SIG]
        .iter()
        .map(|&c| usize::from(c))
        .collect();
    match name {
        n if n.starts_with("A ") => return None,
        "R identity y+p" | "R identity sign bit" => {
            let r = if name.ends_with("y+p") {
                identity_y_plus_p()
            } else {
                identity_sign_bit()
            };
            let s = ed_challenge(&r, a_bytes, mp) * ed_scalar(&FIXTURE_SEED[32..]);
            ed[..32].copy_from_slice(&r);
            ed[32..].copy_from_slice(s.as_bytes());
        }
        "S + L" => {
            let s = add_le(&ed[32..], &L);
            ed[32..].copy_from_slice(&s);
        }
        "S = L" => ed[32..].copy_from_slice(&L),
        "hint indices not increasing" => {
            let mut start = 0;
            let row = cuts.iter().find_map(|&end| {
                let found = (end - start >= 2).then_some(start);
                start = end;
                found
            })?;
            ml.swap(hint + row, hint + row + 1);
        }
        "hint cut decreasing" => {
            assert!(
                ml[hint + OMEGA + 2] > 0,
                "test signature needs hints in row 2"
            );
            ml[hint + OMEGA + 3] = ml[hint + OMEGA + 2] - 1;
        }
        "hint cut above omega" => ml[hint + OMEGA + 3] = (OMEGA + 1) as u8,
        "hint padding not zero" => {
            assert!(cuts[3] < OMEGA, "test signature fills every hint slot");
            ml[hint + cuts[3]] = 1;
        }
        "z at +(gamma1 - beta)" | "z at -(gamma1 - beta)" => {
            let v: u32 = if name.contains('+') { 78 } else { 262_066 };
            ml[32] = v as u8;
            ml[33] = (v >> 8) as u8;
            ml[34] = (ml[34] & 0xfc) | ((v >> 16) as u8 & 0x03);
        }
        other => unreachable!("fixture case {other} has no recipe here"),
    }
    Some(sig)
}

#[test]
fn attestation_rejects_noncanonical_signature() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crypto/vectors/noncanonical-reject.json"
    );
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let fixture_pk = fixture_key().public_key();

    // A W1 committee holding the fixture key and three pool keys, checked by a pool member.
    let mut m: Vec<Member> = members(&[1, 1, 1]);
    m.push(Member {
        key: fixture_pk.clone().into(),
        weight: 1,
    });
    m.sort_by(|a, b| a.key.cmp(&b.key));
    let admitted = AdmittedCommittee::admit(m).unwrap();
    let s = Scheme::new(&CHAIN, &admitted, signing_key(0)).unwrap();
    let index = s.participants().index(&fixture_pk.clone().into()).unwrap();

    let p = proposal(1, 3, 0x21);
    let subject = Subject::<D>::Notarize { proposal: &p };
    let ctx = CompositeContext::new(CompositeRole::Vote, &CHAIN);
    let mp = m_prime(&ctx, &vote_message(&subject));
    let honest = fixture_key().sign(&ctx, &vote_message(&subject)).unwrap();
    let check = |sig: [u8; 2484]| {
        let a = Attestation {
            signer: index,
            signature: VoteSignature(sig).into(),
        };
        s.verify_attestation(&mut rng(), subject, &a, &Sequential)
    };
    // The control: same key, same M, same context.
    assert!(check(honest));

    let mut rebuilt = 0;
    for case in v["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let reason = case["reason"].as_str().unwrap();
        let pk = super::vectors::unhex(case["pk"].as_str().unwrap());
        // Every fixture keeps the fixture key's ML-DSA half.
        assert_eq!(pk[..MLDSA_PK], fixture_pk.as_bytes()[..MLDSA_PK], "{name}");
        match rebuild(name, &honest, &mp) {
            None => {
                // A key case: the key cannot decode, so it can never be a member. The control
                // is the fixture's real key, which is one.
                let err = ValidatorKey::from_bytes(&pk).unwrap_err();
                assert_eq!(err.kind(), reason, "{name}");
            }
            Some(sig) => {
                assert_eq!(pk, fixture_pk.as_bytes(), "{name}: same key");
                assert_ne!(sig, honest, "{name}");
                assert!(!check(sig), "{name} accepted");
                let err = fixture_pk
                    .verify(&ctx, &vote_message(&subject), &sig)
                    .unwrap_err();
                assert_eq!(err.kind(), reason, "{name}");
                // Where the fixture says ZIP-215 alone accepts, it does here too, so only the
                // canonical checks reject the case.
                if case["zip215_accepts"].as_bool().unwrap() {
                    let a: [u8; 32] = fixture_pk.as_bytes()[MLDSA_PK..].try_into().unwrap();
                    let e: [u8; 64] = sig[MLDSA_SIG..].try_into().unwrap();
                    ed25519_consensus::VerificationKey::try_from(a)
                        .unwrap()
                        .verify(&ed25519_consensus::Signature::from(e), &mp)
                        .unwrap();
                }
                rebuilt += 1;
            }
        }
    }
    assert_eq!(rebuilt, 10, "R ×2, S ×2, hint ×4, z ×2");
}
