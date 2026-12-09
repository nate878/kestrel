//! Reference verifiers (libcrux, aws-lc-rs) for the S2 differential tests, and the vector
//! cross-checks against them (spec N1–N5).

use aws_lc_rs::signature::{ED25519, ML_DSA_44, UnparsedPublicKey};
use curve25519_dalek_ng::constants::{ED25519_BASEPOINT_POINT, EIGHT_TORSION};
use curve25519_dalek_ng::scalar::Scalar;
use libcrux_ml_dsa::ml_dsa_44::{MLDSA44Signature, MLDSA44VerificationKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha512};

use crate::composite::*;
use crate::differential::{Input, kestrel_composite};
use crate::testutil::*;

// ---- Reference verdicts. A wrong length is "invalid", as RFC 10073 §3.3 step 2 says. ----

pub(crate) fn libcrux_mldsa(pk: &[u8], ctx: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    let (Ok(pk), Ok(sig)) = (<[u8; 1312]>::try_from(pk), <[u8; 2420]>::try_from(sig)) else {
        return false;
    };
    let (pk, sig) = (MLDSA44VerificationKey::new(pk), MLDSA44Signature::new(sig));
    libcrux_ml_dsa::ml_dsa_44::verify(&pk, msg, ctx, &sig).is_ok()
}

pub(crate) fn awslc_mldsa(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    UnparsedPublicKey::new(&ML_DSA_44, pk)
        .verify(msg, sig)
        .is_ok()
}

pub(crate) fn libcrux_ed(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    let (Ok(pk), Ok(sig)) = (<[u8; 32]>::try_from(pk), <[u8; 64]>::try_from(sig)) else {
        return false;
    };
    libcrux_ed25519::verify(msg, &pk, &sig).is_ok()
}

pub(crate) fn awslc_ed(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    pk.len() == 32
        && UnparsedPublicKey::new(&ED25519, pk)
            .verify(msg, sig)
            .is_ok()
}

/// RFC 10073 M', written out again here rather than calling `m_prime`.
pub(crate) fn ref_m_prime(ctx: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut v = b"CompositeAlgorithmSignatures2025COMPSIG-MLDSA44-Ed25519-SHA512".to_vec();
    v.push(ctx.len() as u8);
    v.extend_from_slice(ctx);
    v.extend_from_slice(&Sha512::digest(msg));
    v
}

/// Non-canonical vectors (N1–N4). The references reject every encoding case. They do not reject
/// small-order keys, so a forged signature under such a key can pass them; Kestrel rejects the key.
#[test]
fn noncanonical_rejected_by_references() {
    let v = load("noncanonical-reject.json");
    let (ctx, msg) = (unhex(field(&v, "ctx")), unhex(field(&v, "msg")));
    let mp = ref_m_prime(&ctx, &msg);
    for c in v["cases"].as_array().unwrap() {
        let (pk, sig) = (unhex(field(c, "pk")), unhex(field(c, "sig")));
        let ml = libcrux_mldsa(&pk[..MLDSA_PK_LEN], LABEL, &mp, &sig[..MLDSA_SIG_LEN]);
        let (pe, se) = (&pk[MLDSA_PK_LEN..], &sig[MLDSA_SIG_LEN..]);
        let refs = [ml && libcrux_ed(pe, &mp, se), ml && awslc_ed(pe, &mp, se)];
        if field(c, "reason") != "small-order A" {
            assert_eq!(refs, [false, false], "{}", field(c, "name"));
        } else if refs != [false, false] {
            eprintln!("references accept the forgery under {}", field(c, "name"));
        }
    }
}

// ---- N5: the classified ZIP-215 difference. ----

/// Signatures whose [S]B − R − [k]A is a non-zero small-order point. Kestrel (cofactored ZIP-215)
/// accepts them; cofactorless verifiers reject. Only the key holder can make one.
fn torsion_json() -> Value {
    let k = CompositeSigningKey::from_bytes(&[0x61; 64]);
    let ctx = crate::context::CompositeContext::new(
        crate::context::CompositeRole::Vote,
        &crate::context::ChainId([0x11; 32]),
    );
    let msg = b"kestrel torsion vector".to_vec();
    let mp = m_prime(LABEL, ctx.as_bytes(), &msg);
    let ml_sig = k.mldsa_sign(&mp).unwrap();
    let pk_full = k.public_key();
    let ml_pk = &pk_full.as_bytes()[..MLDSA_PK_LEN];
    let a = ed_scalar(k.ed_seed());
    let r = Scalar::from_bytes_mod_order([0x2a; 32]);
    let t = EIGHT_TORSION[1];
    let honest_a = (a * ED25519_BASEPOINT_POINT).compress().to_bytes();
    let mixed_a = (a * ED25519_BASEPOINT_POINT + t).compress().to_bytes();
    let cases = [
        (
            "R with an order-8 component",
            honest_a,
            (r * ED25519_BASEPOINT_POINT + t).compress().to_bytes(),
        ),
        ("A with an order-8 component", mixed_a, base_mul(&r)),
    ];
    let cases: Vec<Value> = cases
        .iter()
        .map(|(name, a_enc, r_enc)| {
            let s = r + ed_challenge(r_enc, a_enc, &mp) * a;
            let mut pk = ml_pk.to_vec();
            pk.extend_from_slice(a_enc);
            let mut sig = ml_sig.to_vec();
            sig.extend_from_slice(r_enc);
            sig.extend_from_slice(s.as_bytes());
            json!({"name": name, "pk": hex(&pk), "sig": hex(&sig), "kestrel": "accept", "cofactorless": "reject"})
        })
        .collect();
    json!({
        "source": "Kestrel crypto spec N5: the only class where ZIP-215 and cofactorless verifiers differ",
        "ctx": hex(ctx.as_bytes()), "msg": hex(&msg), "cases": cases,
    })
}

#[test]
fn torsion_vectors() {
    let v = load("ed25519-torsion.json");
    assert_eq!(v, torsion_json(), "vectors drifted from the code");
    let (ctx, msg) = (unhex(field(&v, "ctx")), unhex(field(&v, "msg")));
    let mp = ref_m_prime(&ctx, &msg);
    for c in v["cases"].as_array().unwrap() {
        let (pk, sig) = (unhex(field(c, "pk")), unhex(field(c, "sig")));
        let i = Input {
            pk: pk.clone(),
            ctx: ctx.clone(),
            msg: msg.clone(),
            sig: sig.clone(),
        };
        assert!(kestrel_composite(&i), "{}", field(c, "name"));
        let (pe, se) = (&pk[MLDSA_PK_LEN..], &sig[MLDSA_SIG_LEN..]);
        assert!(
            !libcrux_ed(pe, &mp, se) && !awslc_ed(pe, &mp, se),
            "{}",
            field(c, "name")
        );
    }
}

#[test]
#[ignore = "regenerates the published vectors; run only with a spec change"]
fn regenerate_vectors() {
    store("ed25519-torsion.json", &torsion_json());
}
