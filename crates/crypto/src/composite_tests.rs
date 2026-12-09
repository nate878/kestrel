//! Tests for the composite (spec M1–M3, N1–N4). Vectors are in `vectors/`.

use super::*;
use crate::context::{ChainId, CompositeContext, CompositeRole};
use crate::testutil::*;
use curve25519_dalek_ng::scalar::Scalar;
use serde_json::{Value, json};

pub(crate) fn key(b: u8) -> CompositeSigningKey {
    CompositeSigningKey::from_bytes(&[b; PRIVATE_KEY_LEN], CompositePurpose::ValidatorConsensus)
        .unwrap()
}

/// The purpose whose key signs `role` (spec C3).
pub(crate) fn purpose_for(role: CompositeRole) -> CompositePurpose {
    *CompositePurpose::ALL
        .iter()
        .find(|p| p.allows(role))
        .unwrap()
}

pub(crate) fn key_for(sk: &[u8; PRIVATE_KEY_LEN], role: CompositeRole) -> CompositeSigningKey {
    CompositeSigningKey::from_bytes(sk, purpose_for(role)).unwrap()
}

fn vote_ctx() -> CompositeContext {
    CompositeContext::new(CompositeRole::Vote, &ChainId([0x11; 32]))
}

const ROLES: [CompositeRole; 4] = CompositeRole::ALL;

#[test]
fn m_prime_matches_rfc_sample() {
    // RFC 10073 message-format sample (lamps-wg `messageFormatSample_ctx.md` at f0627ab).
    let m = unhex("00010203040506070809");
    let ctx = unhex("0813061205162623");
    let expected = unhex(concat!(
        "436f6d706f73697465416c676f726974686d5369676e61747572657332303235",
        "434f4d505349472d4d4c44534136352d45434453412d503235362d534841353132",
        "080813061205162623",
        "0f89ee1fcb7b0a4f7809d1267a029719004c5a5e5ec323a7c3523a20974f9a3f",
        "202f56fadba4cd9e8d654ab9f2e96dc5c795ea176fa20ede8d854c342f903533",
    ));
    assert_eq!(
        m_prime(b"COMPSIG-MLDSA65-ECDSA-P256-SHA512", &ctx, &m),
        expected
    );
}

#[test]
fn rfc10073_vector() {
    let v = load("rfc10073-mldsa44-ed25519.json");
    let sk: [u8; PRIVATE_KEY_LEN] = unhex(field(&v, "sk")).try_into().unwrap();
    let pk = unhex(field(&v, "pk"));
    assert_eq!(
        key_for(&sk, CompositeRole::Vote).public_key().as_bytes(),
        pk.as_slice()
    );
    let pk = CompositePublicKey::from_bytes(&pk).unwrap();
    let (m, ctx) = (unhex(field(&v, "m")), unhex(field(&v, "ctx")));
    let (s, s_ctx) = (unhex(field(&v, "s")), unhex(field(&v, "sWithContext")));
    pk.verify_raw(&[], &m, &s).unwrap();
    pk.verify_raw(&ctx, &m, &s_ctx).unwrap();
    assert!(pk.verify_raw(&[], &m, &s_ctx).is_err());
    assert!(pk.verify_raw(&ctx, &m, &s).is_err());
}

#[test]
fn sign_verify_and_reject_changes() {
    let k = key(1);
    let pk = CompositePublicKey::from_bytes(k.public_key().as_bytes()).unwrap();
    let sig = k.sign(&vote_ctx(), b"msg").unwrap();
    pk.verify(&vote_ctx(), b"msg", &sig).unwrap();
    assert!(pk.verify(&vote_ctx(), b"msh", &sig).is_err());
    let tx = CompositeContext::new(CompositeRole::Handshake, &ChainId([0x11; 32]));
    assert!(pk.verify(&tx, b"msg", &sig).is_err());
    let other = CompositePublicKey::from_bytes(key(2).public_key().as_bytes()).unwrap();
    assert!(other.verify(&vote_ctx(), b"msg", &sig).is_err());
}

#[test]
fn both_halves_required() {
    let (k1, k2) = (key(1), key(2));
    let pk = k1.public_key();
    let (s1, s2) = (
        k1.sign(&vote_ctx(), b"m").unwrap(),
        k2.sign(&vote_ctx(), b"m").unwrap(),
    );
    let mut spliced = s1;
    spliced[MLDSA_SIG_LEN..].copy_from_slice(&s2[MLDSA_SIG_LEN..]);
    assert_eq!(
        pk.verify(&vote_ctx(), b"m", &spliced).unwrap_err(),
        Error::Ed25519Rejected
    );
    let mut spliced = s1;
    spliced[..MLDSA_SIG_LEN].copy_from_slice(&s2[..MLDSA_SIG_LEN]);
    assert_eq!(
        pk.verify(&vote_ctx(), b"m", &spliced).unwrap_err(),
        Error::MlDsaRejected
    );
}

#[test]
fn lengths_are_exact() {
    let k = key(1);
    let pk = k.public_key();
    let sig = k.sign(&vote_ctx(), b"m").unwrap();
    assert!(matches!(
        pk.verify(&vote_ctx(), b"m", &sig[1..]),
        Err(Error::Length { .. })
    ));
    let mut long = sig.to_vec();
    long.push(0);
    assert!(matches!(
        pk.verify(&vote_ctx(), b"m", &long),
        Err(Error::Length { .. })
    ));
    let mut pk_long = pk.as_bytes().to_vec();
    pk_long.push(0);
    assert!(matches!(
        CompositePublicKey::from_bytes(&pk_long),
        Err(Error::Length { .. })
    ));
}

#[test]
fn private_key_roundtrips() {
    let sk = [9u8; PRIVATE_KEY_LEN];
    assert_eq!(*key_for(&sk, CompositeRole::Tx).to_bytes(), sk);
}

#[test]
fn mldsa_pk_reencodes() {
    let pk = key(3).public_key();
    let enc = &pk.as_bytes()[..MLDSA_PK_LEN];
    let decoded = decode_mldsa_pk(enc).unwrap();
    assert_eq!(decoded.encode().as_slice(), enc);
}

#[test]
fn debug_is_redacted() {
    let k = key_for(&[0xab; PRIVATE_KEY_LEN], CompositeRole::Tx);
    let s = format!("{k:?}");
    assert!(
        s.contains("redacted") && !s.contains("ab, ab") && !s.contains("abab"),
        "{s}"
    );
}

#[test]
fn deterministic_vectors() {
    let v = load("composite-deterministic.json");
    assert_eq!(
        v,
        deterministic_vectors_json(),
        "vectors drifted from the code"
    );
    for e in v["entries"].as_array().unwrap() {
        let role = ROLES
            .iter()
            .find(|r| format!("{r:?}") == field(e, "role"))
            .unwrap();
        let k = key_for(&unhex(field(e, "sk")).try_into().unwrap(), *role);
        let ctx = CompositeContext::new(
            *role,
            &ChainId(unhex(field(e, "chain_id")).try_into().unwrap()),
        );
        let msg = unhex(field(e, "msg"));
        let (a, b) = (
            k.sign_deterministic(&ctx, &msg).unwrap(),
            k.sign_deterministic(&ctx, &msg).unwrap(),
        );
        assert_eq!(a, b);
        assert_eq!(hex(&a), field(e, "sig"));
        k.public_key().verify(&ctx, &msg, &a).unwrap();
    }
}

#[test]
fn noncanonical_vectors() {
    let v = load("noncanonical-reject.json");
    assert_eq!(v, noncanonical_json(), "vectors drifted from the code");
    let (ctx, msg) = (unhex(field(&v, "ctx")), unhex(field(&v, "msg")));
    for c in v["cases"].as_array().unwrap() {
        let name = field(c, "name");
        let (pk, sig) = (unhex(field(c, "pk")), unhex(field(c, "sig")));
        let err = CompositePublicKey::from_bytes(&pk)
            .and_then(|pk| pk.verify_raw(&ctx, &msg, &sig))
            .expect_err(name);
        assert_eq!(err.kind(), field(c, "reason"), "{name}");
        // Where the vector says so, ZIP-215 alone accepts the Ed25519 half: only the canonical
        // checks reject it.
        if c["zip215_accepts"].as_bool().unwrap() {
            let a: [u8; 32] = pk[MLDSA_PK_LEN..].try_into().unwrap();
            let e: [u8; 64] = sig[MLDSA_SIG_LEN..].try_into().unwrap();
            let vk = ed25519_consensus::VerificationKey::try_from(a).unwrap();
            let mp = m_prime(LABEL, &ctx, &msg);
            vk.verify(&ed25519_consensus::Signature::from(e), &mp)
                .expect(name);
        }
    }
}

fn deterministic_vectors_json() -> Value {
    let entries: Vec<Value> = ROLES
        .iter()
        .enumerate()
        .map(|(i, role)| {
            let sk = [i as u8 + 0x40; PRIVATE_KEY_LEN];
            let chain = [i as u8 + 0x70; 32];
            let msg = format!("kestrel composite vector {i}").into_bytes();
            let ctx = CompositeContext::new(*role, &ChainId(chain));
            let sig = key_for(&sk, *role).sign_deterministic(&ctx, &msg).unwrap();
            json!({
                "role": format!("{role:?}"), "sk": hex(&sk), "chain_id": hex(&chain),
                "ctx": hex(ctx.as_bytes()), "msg": hex(&msg),
                "pk": hex(key_for(&sk, *role).public_key().as_bytes()),
                "sig": hex(&sig),
            })
        })
        .collect();
    json!({
        "source": "Kestrel crypto spec M2: deterministic composite signatures, one per composite role",
        "entries": entries,
    })
}

/// Every case carries a valid ML-DSA half, so only the named check can reject it.
fn noncanonical_json() -> Value {
    let k = key(0x21);
    let (ctx, msg) = (vote_ctx(), b"kestrel noncanonical vector".to_vec());
    let mp = m_prime(LABEL, ctx.as_bytes(), &msg);
    let ml_sig = k.mldsa_sign(&mp, None::<&mut getrandom::SysRng>).unwrap();
    let pk = k.public_key();
    let ml_pk = &pk.as_bytes()[..MLDSA_PK_LEN];
    let a_bytes: [u8; 32] = pk.as_bytes()[MLDSA_PK_LEN..].try_into().unwrap();
    let a = ed_scalar(k.ed_seed());
    let honest = k.sign(&ctx, &msg).unwrap();

    let mut cases = Vec::new();
    let mut push = |name: &str,
                    a_enc: &[u8; 32],
                    ed: [u8; 64],
                    ml: &[u8],
                    reason: &str,
                    zip: bool| {
        let mut sig = ml.to_vec();
        sig.extend_from_slice(&ed);
        let mut p = ml_pk.to_vec();
        p.extend_from_slice(a_enc);
        cases.push(json!({"name": name, "pk": hex(&p), "sig": hex(&sig), "reason": reason, "zip215_accepts": zip}));
    };
    // Small-order or non-canonical A: with [8]A = 0, ZIP-215 accepts R = [s]B, S = s.
    let s = Scalar::from_bytes_mod_order([5; 32]);
    let mut forged = [0u8; 64];
    forged[..32].copy_from_slice(&base_mul(&s));
    forged[32..].copy_from_slice(s.as_bytes());
    push(
        "A identity y+p",
        &identity_y_plus_p(),
        forged,
        &ml_sig,
        "non-canonical A",
        true,
    );
    push(
        "A identity sign bit",
        &identity_sign_bit(),
        forged,
        &ml_sig,
        "non-canonical A",
        true,
    );
    for (i, t) in curve25519_dalek_ng::constants::EIGHT_TORSION
        .iter()
        .enumerate()
    {
        let enc = t.compress().to_bytes();
        push(
            &format!("A small order {i}"),
            &enc,
            forged,
            &ml_sig,
            "small-order A",
            true,
        );
    }
    let mut off_curve = [0u8; 32];
    off_curve[0] = 2; // y = 2 is not on the curve
    push(
        "A not on curve",
        &off_curve,
        forged,
        &ml_sig,
        "non-canonical A",
        false,
    );
    // Non-canonical R of the identity: ZIP-215 accepts S = k·a, since [8](SB − R − kA) = 0.
    for (name, r) in [
        ("R identity y+p", identity_y_plus_p()),
        ("R identity sign bit", identity_sign_bit()),
    ] {
        let sc = ed_challenge(&r, &a_bytes, &mp) * a;
        let mut ed = [0u8; 64];
        ed[..32].copy_from_slice(&r);
        ed[32..].copy_from_slice(sc.as_bytes());
        push(name, &a_bytes, ed, &ml_sig, "non-canonical R", true);
    }
    let honest_ed: [u8; 64] = honest[MLDSA_SIG_LEN..].try_into().unwrap();
    let mut s_plus_l = honest_ed;
    s_plus_l[32..].copy_from_slice(&add_le(&honest_ed[32..].try_into().unwrap(), &L));
    push("S + L", &a_bytes, s_plus_l, &ml_sig, "S not reduced", false);
    let mut s_eq_l = honest_ed;
    s_eq_l[32..].copy_from_slice(&L);
    push("S = L", &a_bytes, s_eq_l, &ml_sig, "S not reduced", false);
    // ML-DSA-44 hint and z violations (FIPS 204 Algorithms 21 and 27).
    for (name, bad) in mldsa_violations(&ml_sig) {
        push(
            name,
            &a_bytes,
            honest_ed,
            &bad,
            "ML-DSA signature encoding",
            false,
        );
    }
    json!({
        "source": "Kestrel crypto spec N1, N2, N4: every case must be rejected for the given reason",
        "ctx": hex(ctx.as_bytes()), "msg": hex(&msg), "cases": cases,
    })
}

/// ML-DSA-44 layout: c̃ (32) ‖ z (2,304) ‖ h (ω = 80 indices, then K = 4 cuts).
fn mldsa_violations(sig: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    const H: usize = 32 + 2304;
    const OMEGA: usize = 80;
    let cuts: Vec<usize> = sig[H + OMEGA..].iter().map(|&c| c as usize).collect();
    let mut out = Vec::new();
    // Two indices out of order in the first row holding at least two.
    let mut start = 0;
    for &end in &cuts {
        if end - start >= 2 {
            let mut b = sig.to_vec();
            b.swap(H + start, H + start + 1);
            out.push(("hint indices not increasing", b));
            break;
        }
        start = end;
    }
    let mut b = sig.to_vec();
    b[H + OMEGA + 3] = b[H + OMEGA + 2].saturating_sub(1);
    assert!(
        b[H + OMEGA + 3] < b[H + OMEGA + 2],
        "test key needs hints in row 2"
    );
    out.push(("hint cut decreasing", b));
    let mut b = sig.to_vec();
    b[H + OMEGA + 3] = (OMEGA + 1) as u8;
    out.push(("hint cut above omega", b));
    let used = cuts[3];
    assert!(used < OMEGA, "test signature fills every hint slot");
    let mut b = sig.to_vec();
    b[H + used] = 1;
    out.push(("hint padding not zero", b));
    // z[0][0] at the bound γ1 − β (stored as γ1 − z = β = 78), and at −(γ1 − β) (2γ1 − β).
    for (name, v) in [
        ("z at +(gamma1 - beta)", 78u32),
        ("z at -(gamma1 - beta)", 262_066u32),
    ] {
        let mut b = sig.to_vec();
        b[32] = v as u8;
        b[33] = (v >> 8) as u8;
        b[34] = (b[34] & 0xfc) | ((v >> 16) as u8 & 0x03);
        out.push((name, b));
    }
    out
}

#[test]
#[ignore = "regenerates the published vectors; run only with a spec change"]
fn regenerate_vectors() {
    store(
        "composite-deterministic.json",
        &deterministic_vectors_json(),
    );
    store("noncanonical-reject.json", &noncanonical_json());
}

#[test]
fn acvp_mldsa44_sigver() {
    let v = load("acvp-mldsa44-sigver.json");
    for t in v["sigVer"].as_array().unwrap() {
        let pk = decode_mldsa_pk(&unhex(field(t, "pk"))).unwrap();
        let (msg, ctx) = (unhex(field(t, "message")), unhex(field(t, "context")));
        let ok = decode_mldsa_sig(&unhex(field(t, "signature")))
            .is_ok_and(|s| pk.verify_with_context(&msg, &ctx, &s));
        assert_eq!(ok, t["testPassed"].as_bool().unwrap(), "tcId {}", t["tcId"]);
    }
}
