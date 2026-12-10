//! Signing and attestations (V1–V4, V8, V10), and CW's per-scheme cases from `simplex/types.rs`.

use commonware_codec::{Decode, DecodeExt};
use commonware_consensus::simplex::types::{
    ConflictingNotarize, Finalization, Finalize, Notarize, Nullify, Vote,
};
use commonware_cryptography::Verifier as _;
use commonware_cryptography::certificate::{Membership, Scheme as _};
use commonware_parallel::Sequential;
use commonware_utils::iter::NonEmpty;
use kestrel_crypto::id::message_id;

use super::*;

type D = Sha256Digest;

fn notarize(p: &Proposal<D>) -> Subject<'_, D> {
    Subject::Notarize { proposal: p }
}

fn finalize(p: &Proposal<D>) -> Subject<'_, D> {
    Subject::Finalize { proposal: p }
}

#[test]
fn sign_is_deterministic() {
    let s = scheme(&[1, 1, 1, 1], 2);
    assert_eq!(s.me(), Some(Membership::Signer(Participant::new(2))));
    let p = proposal(1, 7, 0xaa);
    let a = s.sign(notarize(&p)).unwrap();
    let b = s.sign(notarize(&p)).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.signer, Participant::new(2));
    // The bytes are C4's M signed under ctx(vote, chain_id).
    assert_eq!(a.signature.get(), Some(&sign_as(2, &CHAIN, &notarize(&p))));
}

#[test]
fn sign_returns_none_for_non_member() {
    // Pool key 5 is not in the four-member committee.
    let admitted = AdmittedCommittee::admit(members(&[1, 1, 1, 1])).unwrap();
    let s = Scheme::new(&CHAIN, &admitted, signing_key(5)).unwrap();
    assert_eq!(s.me(), None);
    assert!(s.sign(notarize(&proposal(1, 1, 0))).is_none());
    assert!(
        s.sign::<D>(Subject::Nullify { round: round(1, 1) })
            .is_none()
    );
}

#[test]
fn vote_kind_and_round_separation() {
    let s = scheme(&[1, 1, 1, 1], 0);
    let p = proposal(3, 9, 0x11);
    let r = round(3, 9);
    let subjects: [Subject<'_, D>; 3] = [notarize(&p), Subject::Nullify { round: r }, finalize(&p)];
    let sigs: Vec<_> = subjects.iter().map(|x| s.sign(*x).unwrap()).collect();
    let v = |x: Subject<'_, D>, a: &Attestation<Scheme>| {
        s.verify_attestation(&mut rng(), x, a, &Sequential)
    };
    for (i, a) in sigs.iter().enumerate() {
        for (j, x) in subjects.iter().enumerate() {
            assert_eq!(v(*x, a), i == j, "signed kind {i}, checked as {j}");
        }
    }
    // Another epoch, another view, another parent: never the same vote.
    let other_epoch = proposal(4, 9, 0x11);
    let other_view = proposal(3, 10, 0x11);
    assert!(!v(notarize(&other_epoch), &sigs[0]));
    assert!(!v(notarize(&other_view), &sigs[0]));
    assert!(!v(Subject::Nullify { round: round(4, 9) }, &sigs[1]));
    assert!(!v(
        Subject::Nullify {
            round: round(3, 10)
        },
        &sigs[1]
    ));
    // Another chain: the same committee under another chain ID rejects it.
    let admitted = AdmittedCommittee::admit(members(&[1, 1, 1, 1])).unwrap();
    let other = Scheme::new(&OTHER_CHAIN, &admitted, signing_key(1)).unwrap();
    assert!(!other.verify_attestation(&mut rng(), notarize(&p), &sigs[0], &Sequential));
}

#[test]
fn attestation_rejects_index_out_of_range() {
    let s = scheme(&[1, 1, 1, 1], 0);
    let p = proposal(1, 1, 0);
    let mut a = s.sign(notarize(&p)).unwrap();
    assert!(s.verify_attestation(&mut rng(), notarize(&p), &a, &Sequential));
    for index in [4, 5, u32::MAX] {
        a.signer = Participant::new(index);
        assert!(!s.verify_attestation(&mut rng(), notarize(&p), &a, &Sequential));
    }
}

#[test]
fn attestation_rejects_other_member_key() {
    let s = scheme(&[1, 1, 1, 1], 0);
    let p = proposal(1, 1, 0);
    // Member 1's signature presented as member 0's.
    let a = attestation(0, sign_as(1, &CHAIN, &notarize(&p)));
    assert!(!s.verify_attestation(&mut rng(), notarize(&p), &a, &Sequential));
    let a = attestation(1, sign_as(1, &CHAIN, &notarize(&p)));
    assert!(s.verify_attestation(&mut rng(), notarize(&p), &a, &Sequential));
}

/// L, little-endian.
const L: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
];
/// ML-DSA-44: the signature is 2,420 bytes; its hint is the last ω + k = 84 bytes.
const MLDSA_SIG: usize = 2420;
const OMEGA: usize = 80;

/// Encoding malleations of a valid signature: each would verify under a lax decoder.
fn malleate(sig: &VoteSignature) -> Vec<(&'static str, VoteSignature)> {
    let mut out = Vec::new();
    // S + L: the Ed25519 equation still holds for S + L (crypto spec N2).
    let mut s_plus_l = sig.clone();
    let s = &mut s_plus_l.0[MLDSA_SIG + 32..];
    let mut carry = 0u16;
    for (b, l) in s.iter_mut().zip(L) {
        let v = u16::from(*b) + u16::from(l) + carry;
        *b = v as u8;
        carry = v >> 8;
    }
    out.push(("S + L", s_plus_l));
    // A non-zero byte in the ML-DSA hint padding (crypto spec N4).
    let hint = MLDSA_SIG - (OMEGA + 4);
    let used = usize::from(sig.0[MLDSA_SIG - 1]);
    if used < OMEGA {
        let mut padded = sig.clone();
        padded.0[hint + used] = 1;
        out.push(("hint padding", padded));
    }
    out
}

#[test]
fn same_subject_other_bytes_is_not_evidence() {
    // An honest node's retry is the same bytes (V2). Another encoding of the same vote never
    // verifies, so it can never stand as a second, conflicting vote (D4 judges messages). Its ID
    // is the subject's (`vote_id_ignores_signature_bytes`). The same check through CW's batcher
    // and reporter needs the engine, so it runs in PR 5's simulation suite.
    let s = scheme(&[1, 1, 1, 1], 0);
    let p = proposal(1, 1, 0);
    let a = s.sign(notarize(&p)).unwrap();
    assert_eq!(a, s.sign(notarize(&p)).unwrap());
    let genuine = a.signature.get().unwrap().clone();
    for (name, other) in malleate(&genuine) {
        assert_ne!(other, genuine);
        let b = attestation(0, other);
        assert!(
            !s.verify_attestation(&mut rng(), notarize(&p), &b, &Sequential),
            "{name}"
        );
    }
}

/// The subject a decoded vote is about.
fn subject_of(v: &Vote<Scheme, D>) -> Subject<'_, D> {
    match v {
        Vote::Notarize(n) => notarize(&n.proposal),
        Vote::Nullify(n) => Subject::Nullify { round: n.round },
        Vote::Finalize(f) => finalize(&f.proposal),
    }
}

#[test]
fn vote_id_ignores_signature_bytes() {
    // V11: the production vote ID is I1's message_id over C4's M under ctx(vote, chain_id).
    let s = scheme(&[1, 1, 1, 1], 3);
    let p = proposal(5, 8, 0x77);
    let votes: [Vote<Scheme, D>; 3] = [
        Vote::Notarize(Notarize::sign(&s, p.clone()).unwrap()),
        Vote::Nullify(Nullify::sign::<D>(&s, round(5, 8)).unwrap()),
        Vote::Finalize(Finalize::sign(&s, p.clone()).unwrap()),
    ];
    let ctx = CompositeContext::new(CompositeRole::Vote, &CHAIN);
    let mut ids = Vec::new();
    for vote in votes {
        let bytes = vote.encode().to_vec();
        // The signature is the last 2,484 bytes; change one of them.
        let mut changed = bytes.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        let a = Vote::<Scheme, D>::decode(bytes).unwrap();
        let b = Vote::<Scheme, D>::decode(changed).unwrap();
        assert_ne!(a.encode(), b.encode());
        let id = s.verifier().vote_id(&subject_of(&a));
        assert_eq!(id, s.verifier().vote_id(&subject_of(&b)));
        // Independently framed M (tests/mod.rs) gives the same ID and the same message.
        assert_eq!(
            s.verifier().vote_message(&subject_of(&a)),
            vote_message(&subject_of(&a))
        );
        assert_eq!(id, message_id(&ctx, &vote_message(&subject_of(&a))));
        ids.push(id);
    }
    // One ID per kind.
    assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
}

#[test]
fn identity_verify_fails_closed() {
    let key = &pool()[0].key;
    let ns = b"KESTREL_SIMPLEX";
    // Even a signature that is valid for these bytes under the vote context is refused.
    let msg = b"handshake transcript";
    let mut m = vec![ns.len() as u8];
    m.extend_from_slice(ns);
    m.extend_from_slice(msg);
    let ctx = CompositeContext::new(CompositeRole::Vote, &CHAIN);
    let sig = VoteSignature(signing_key(0).sign(&ctx, &m).unwrap());
    key.composite().verify(&ctx, &m, &sig.0).unwrap();
    assert!(!key.verify(ns, msg, &sig));
    assert!(!key.verify(b"", b"", &VoteSignature([0; 2484])));
}

#[test]
fn validator_key_codec() {
    let key = &pool()[3].key;
    let bytes = key.encode();
    assert_eq!(bytes.len(), 1344);
    assert_eq!(&ValidatorKey::decode(bytes).unwrap(), key);
    // Non-canonical keys do not decode (crypto spec N1).
    let mut bad = key.encode().to_vec();
    bad[1312..].copy_from_slice(&[0; 32]);
    bad[1312] = 1;
    assert!(ValidatorKey::decode(bad.clone()).is_err());
    assert!(ValidatorKey::decode(key.encode()[..1343].to_vec()).is_err());
}

#[test]
fn votes_round_trip_and_verify() {
    let s = scheme(&[1, 1, 1, 1], 1);
    let p = proposal(2, 5, 0x33);
    let votes: [Vote<Scheme, D>; 3] = [
        Vote::Notarize(Notarize::sign(&s, p.clone()).unwrap()),
        Vote::Nullify(Nullify::sign::<D>(&s, round(2, 5)).unwrap()),
        Vote::Finalize(Finalize::sign(&s, p.clone()).unwrap()),
    ];
    for vote in votes {
        let bytes = vote.encode();
        let back = Vote::<Scheme, D>::decode(bytes.clone()).unwrap();
        assert_eq!(back.encode(), bytes);
        let ok = match &back {
            Vote::Notarize(v) => v.verify(&mut rng(), &s, &Sequential),
            Vote::Nullify(v) => v.verify::<_, D>(&mut rng(), &s, &Sequential),
            Vote::Finalize(v) => v.verify(&mut rng(), &s, &Sequential),
        };
        assert!(ok);
        // A vote decodes only with exactly one 2,484-byte signature (V7).
        assert!(Vote::<Scheme, D>::decode(bytes[..bytes.len() - 1].to_vec()).is_err());
        let mut longer = bytes.to_vec();
        longer.push(0);
        assert!(Vote::<Scheme, D>::decode(longer.clone()).is_err());
    }
}

#[test]
fn finalization_round_trip_wrong_scheme_and_conflicts() {
    let weights = [1, 1, 1, 1];
    let schemes: Vec<Scheme> = (0..4).map(|i| scheme(&weights, i)).collect();
    let p = proposal(1, 4, 0x44);
    let finalizes: Vec<_> = schemes[..3]
        .iter()
        .map(|s| Finalize::sign(s, p.clone()).unwrap())
        .collect();
    let f = Finalization::from_finalizes(
        &schemes[0],
        NonEmpty::try_new(finalizes.iter()).unwrap(),
        &Sequential,
    )
    .unwrap();
    let bytes = f.encode();
    let back = Finalization::<Scheme, D>::decode_cfg(bytes, &4).unwrap();
    assert_eq!(back, f);
    // Wallets check with the verifier alone (wallet-trust E2).
    let wallet = verifier(&weights);
    assert!(back.verify(&mut rng(), &wallet, &Sequential));
    // Wrong scheme: another committee (keys 4 .. 8) rejects it.
    let others = Committee::new(
        pool()[4..8]
            .iter()
            .map(|k| Member {
                key: k.key.clone(),
                weight: 1,
            })
            .collect(),
    )
    .unwrap();
    assert!(!back.verify(
        &mut rng(),
        &CommitteeVerifier::new(&CHAIN, &others),
        &Sequential
    ));
    // Two notarizes by one signer for different proposals are evidence that verifies.
    let a = Notarize::sign(&schemes[2], proposal(1, 4, 0x01)).unwrap();
    let b = Notarize::sign(&schemes[2], proposal(1, 4, 0x02)).unwrap();
    assert!(ConflictingNotarize::new(a, b).verify(&mut rng(), &schemes[0], &Sequential));
}
