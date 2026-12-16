//! Handshake spec I1–I3 and B2: the identity CW's p2p authenticates with. The process chain is
//! global, so each test sets the one it needs; nextest runs every test in its own process.

use commonware_cryptography::{Signer as _, Verifier as _};
use commonware_math::algebra::Random as _;
use commonware_utils::rng::TestRng;
use commonware_utils::union_unique;
use kestrel_crypto::context::{ChainId, CompositeContext, CompositeRole};

use super::{CHAIN, OTHER_CHAIN, pool, signing_key};
use crate::handshake::{HandshakeSigner, interim_namespace, process_chain, set_process_chain};
use crate::key::VoteSignature;

const SUMMARY: [u8; 32] = [7; 32];

/// A composite signature over I1's message under `role` and `chain`.
fn signed(role: CompositeRole, chain: &ChainId, ns: &[u8], msg: &[u8]) -> VoteSignature {
    let ctx = CompositeContext::new(role, chain);
    VoteSignature(signing_key(0).sign(&ctx, &union_unique(ns, msg)).unwrap())
}

#[test]
fn identity_verify_handshake_role() {
    set_process_chain(CHAIN).unwrap();
    let key = &pool()[0].key;
    // SAKE's call: an empty namespace and the 32-byte transcript summary.
    let sig = signed(CompositeRole::Handshake, &CHAIN, b"", &SUMMARY);
    assert!(key.verify(b"", &SUMMARY, &sig));
    assert!(!key.verify(b"", &[8; 32], &sig));
    assert!(!pool()[1].key.verify(b"", &SUMMARY, &sig));
}

#[test]
fn identity_rejects_vote_role() {
    set_process_chain(CHAIN).unwrap();
    let sig = signed(CompositeRole::Vote, &CHAIN, b"", &SUMMARY);
    assert!(!pool()[0].key.verify(b"", &SUMMARY, &sig));
}

#[test]
fn identity_rejects_other_chain() {
    set_process_chain(CHAIN).unwrap();
    let sig = signed(CompositeRole::Handshake, &OTHER_CHAIN, b"", &SUMMARY);
    assert!(!pool()[0].key.verify(b"", &SUMMARY, &sig));
}

#[test]
fn identity_rejects_unset_chain() {
    assert!(process_chain().is_none());
    let sig = signed(CompositeRole::Handshake, &CHAIN, b"", &SUMMARY);
    assert!(!pool()[0].key.verify(b"", &SUMMARY, &sig));
    assert!(HandshakeSigner::new(signing_key(0)).is_err());
}

#[test]
fn identity_rejects_stripped_half() {
    set_process_chain(CHAIN).unwrap();
    let key = &pool()[0].key;
    let sig = signed(CompositeRole::Handshake, &CHAIN, b"", &SUMMARY);
    assert!(key.verify(b"", &SUMMARY, &sig));
    // ML-DSA-44's 2,420 bytes, then Ed25519's 64: each half alone, the other zeroed.
    let mut mldsa_only = sig.clone();
    mldsa_only.0[2420..].fill(0);
    let mut ed25519_only = sig.clone();
    ed25519_only.0[..2420].fill(0);
    assert!(!key.verify(b"", &SUMMARY, &mldsa_only));
    assert!(!key.verify(b"", &SUMMARY, &ed25519_only));
}

#[test]
fn handshake_signer_only_handshake_role() {
    set_process_chain(CHAIN).unwrap();
    let signer = HandshakeSigner::new(signing_key(0)).unwrap();
    let sig = signer.sign(b"ns", &SUMMARY);
    let m = union_unique(b"ns", &SUMMARY);
    let composite = pool()[0].key.composite();
    let handshake = CompositeContext::new(CompositeRole::Handshake, &CHAIN);
    let vote = CompositeContext::new(CompositeRole::Vote, &CHAIN);
    assert!(composite.verify(&handshake, &m, &sig.0).is_ok());
    assert!(composite.verify(&vote, &m, &sig.0).is_err());
}

#[test]
fn handshake_signer_verifies_under_validator_key() {
    set_process_chain(CHAIN).unwrap();
    let signer = HandshakeSigner::new(signing_key(0)).unwrap();
    assert_eq!(signer.public_key(), pool()[0].key);
    assert!(
        signer
            .public_key()
            .verify(b"ns", &SUMMARY, &signer.sign(b"ns", &SUMMARY))
    );
}

#[test]
fn handshake_signer_is_deterministic() {
    set_process_chain(CHAIN).unwrap();
    let signer = HandshakeSigner::new(signing_key(0)).unwrap();
    assert_eq!(signer.sign(b"", &SUMMARY), signer.sign(b"", &SUMMARY));
}

#[test]
fn process_chain_set_once() {
    assert!(set_process_chain(ChainId([0; 32])).is_err(), "all zeros");
    set_process_chain(CHAIN).unwrap();
    set_process_chain(CHAIN).unwrap();
    assert!(set_process_chain(OTHER_CHAIN).is_err());
    assert_eq!(process_chain(), Some(CHAIN));
}

#[test]
fn random_signer_unset_chain_verifies_nowhere() {
    let signer = HandshakeSigner::random(TestRng::new(9));
    let sig = signer.sign(b"", &SUMMARY);
    set_process_chain(CHAIN).unwrap();
    assert!(!signer.public_key().verify(b"", &SUMMARY, &sig));
    // Once the chain is set, the same signer's signatures verify.
    let sig = signer.sign(b"", &SUMMARY);
    assert!(signer.public_key().verify(b"", &SUMMARY, &sig));
}

#[test]
fn interim_namespace_differs_from_s3() {
    let ctx = CompositeContext::new(CompositeRole::Handshake, &CHAIN);
    let interim = interim_namespace(&CHAIN);
    assert!(interim.starts_with(ctx.as_bytes()));
    let mut s3 = ctx.as_bytes().to_vec();
    s3.extend_from_slice(b"x25519mlkem768/sake-v1/cups-v1/chacha20poly1305");
    assert_ne!(interim, s3);
    assert_ne!(interim_namespace(&OTHER_CHAIN), interim);
}
