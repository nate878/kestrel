//! Signing tests for the composite (spec C3, M1, M2): key purposes, hedged and deterministic
//! ML-DSA, and Ed25519 signatures from `ed25519-dalek`.

use super::tests::{key_for, purpose_for};
use super::*;
use crate::context::{ChainId, CompositeContext};

fn ctx(role: CompositeRole) -> CompositeContext {
    CompositeContext::new(role, &ChainId([0x33; 32]))
}

#[test]
fn key_purpose_enforced() {
    for purpose in CompositePurpose::ALL {
        let k = CompositeSigningKey::from_bytes(&[0x44; PRIVATE_KEY_LEN], purpose).unwrap();
        for role in CompositeRole::ALL {
            let r = k.sign(&ctx(role), b"m");
            if purpose.allows(role) {
                k.public_key()
                    .verify(&ctx(role), b"m", &r.unwrap())
                    .unwrap();
            } else {
                assert_eq!(r.unwrap_err().kind(), "key purpose", "{purpose:?} {role:?}");
            }
        }
    }
    // The role table (spec C3): each role has exactly one purpose.
    use CompositeRole::*;
    assert_eq!(purpose_for(Tx), CompositePurpose::AccountSpending);
    assert_eq!(
        purpose_for(PaymentRequest),
        CompositePurpose::AccountSpending
    );
    assert_eq!(purpose_for(Vote), CompositePurpose::ValidatorConsensus);
    assert_eq!(purpose_for(Handshake), CompositePurpose::ValidatorConsensus);
    for role in CompositeRole::ALL {
        let n = CompositePurpose::ALL
            .iter()
            .filter(|p| p.allows(role))
            .count();
        assert_eq!(n, 1, "{role:?}");
    }
}

/// `vote` and `handshake` sign deterministically (M1; decisions 0003 and 0023).
#[test]
fn consensus_key_signing_is_deterministic() {
    for role in [CompositeRole::Vote, CompositeRole::Handshake] {
        let k = key_for(&[0x45; PRIVATE_KEY_LEN], role);
        let c = ctx(role);
        let a = k.sign(&c, b"vote").unwrap();
        assert_eq!(a, k.sign(&c, b"vote").unwrap(), "{role:?}");
        assert_eq!(a, k.sign_deterministic(&c, b"vote").unwrap(), "{role:?}");
    }
}

#[test]
fn hedged_signatures_differ() {
    for role in [CompositeRole::Tx, CompositeRole::PaymentRequest] {
        let k = key_for(&[0x46; PRIVATE_KEY_LEN], role);
        let c = ctx(role);
        let (a, b) = (k.sign(&c, b"pay").unwrap(), k.sign(&c, b"pay").unwrap());
        // The ML-DSA halves differ; the Ed25519 halves are RFC 8032 deterministic.
        assert_ne!(a[..MLDSA_SIG_LEN], b[..MLDSA_SIG_LEN], "{role:?}");
        assert_eq!(a[MLDSA_SIG_LEN..], b[MLDSA_SIG_LEN..], "{role:?}");
        assert_ne!(a, k.sign_deterministic(&c, b"pay").unwrap(), "{role:?}");
        let pk = k.public_key();
        pk.verify(&c, b"pay", &a).unwrap();
        pk.verify(&c, b"pay", &b).unwrap();
    }
}

/// `ed25519-dalek` signs, `ed25519-consensus` verifies: both must produce identical RFC 8032 bytes.
#[test]
fn dalek_signatures_match_ed25519_consensus() {
    let mut state = 0x5eed_u64;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as u8
    };
    for i in 0..500 {
        let seed: [u8; 32] = core::array::from_fn(|_| next());
        let msg: Vec<u8> = (0..i % 97).map(|_| next()).collect();
        let dalek = ed25519_dalek::SigningKey::from_bytes(&seed);
        let consensus = ed25519_consensus::SigningKey::from(seed);
        assert_eq!(
            dalek.verifying_key().as_bytes(),
            ed25519_consensus::VerificationKey::from(&consensus).as_bytes()
        );
        assert_eq!(
            dalek.sign(&msg).to_bytes(),
            consensus.sign(&msg).to_bytes(),
            "case {i}"
        );
    }
}

/// An OS generator that always fails.
struct FailingRng;

impl getrandom::rand_core::TryRng for FailingRng {
    type Error = getrandom::Error;
    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Err(getrandom::Error::UNEXPECTED)
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Err(getrandom::Error::UNEXPECTED)
    }
    fn try_fill_bytes(&mut self, _: &mut [u8]) -> Result<(), Self::Error> {
        Err(getrandom::Error::UNEXPECTED)
    }
}

impl getrandom::rand_core::TryCryptoRng for FailingRng {}

/// M1: if the OS generator fails, hedged signing returns an error: no signature, no deterministic
/// fallback and no panic.
#[test]
fn os_randomness_failure_is_an_error() {
    for role in [CompositeRole::Tx, CompositeRole::PaymentRequest] {
        let k = key_for(&[0x47; PRIVATE_KEY_LEN], role);
        let c = ctx(role);
        let r = k.sign_with(&c, b"pay", Some(&mut FailingRng));
        assert_eq!(r.unwrap_err().kind(), "ML-DSA signing", "{role:?}");
        // The same call with a working generator signs.
        let sig = k
            .sign_with(&c, b"pay", Some(&mut getrandom::SysRng))
            .unwrap();
        k.public_key().verify(&c, b"pay", &sig).unwrap();
    }
}
