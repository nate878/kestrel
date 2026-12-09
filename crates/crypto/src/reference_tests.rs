//! Reference verifiers (libcrux, aws-lc-rs) for the S2 differential tests, and the vector
//! cross-checks against them (spec N1–N5).

use aws_lc_rs::signature::{ED25519, ML_DSA_44, UnparsedPublicKey};
use curve25519_dalek_ng::constants::{ED25519_BASEPOINT_POINT, EIGHT_TORSION};
use curve25519_dalek_ng::edwards::{CompressedEdwardsY, EdwardsPoint};
use curve25519_dalek_ng::scalar::Scalar;
use curve25519_dalek_ng::traits::{Identity, IsIdentity};
use libcrux_ml_dsa::ml_dsa_44::{MLDSA44Signature, MLDSA44VerificationKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha512};

use crate::composite::*;
use crate::differential::{Input, kestrel_composite};
use crate::testutil::*;

// ---- Reference verdicts. A wrong length is "invalid", as RFC 10073 §3.3 step 2 says. ----

/// The reference crates and the libcrux ML-DSA backends that run, printed with every D1–D3 run
/// (spec D5).
pub(crate) fn reference_versions() -> String {
    let avx2 = if avx2_available() {
        "portable+avx2"
    } else {
        "portable"
    };
    format!("libcrux-ml-dsa 0.0.12 ({avx2}), libcrux-ed25519 0.0.11, aws-lc-rs 1.19.0")
}

fn avx2_available() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

fn mldsa_parts(pk: &[u8], sig: &[u8]) -> Option<(MLDSA44VerificationKey, MLDSA44Signature)> {
    let pk = <[u8; 1312]>::try_from(pk).ok()?;
    let sig = <[u8; 2420]>::try_from(sig).ok()?;
    Some((MLDSA44VerificationKey::new(pk), MLDSA44Signature::new(sig)))
}

/// libcrux's portable backend, called explicitly.
pub(crate) fn libcrux_mldsa_portable(pk: &[u8], ctx: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    mldsa_parts(pk, sig).is_some_and(|(pk, sig)| {
        libcrux_ml_dsa::ml_dsa_44::portable::verify(&pk, msg, ctx, &sig).is_ok()
    })
}

/// libcrux's AVX2 backend, or `None` where the CPU or target lacks AVX2.
pub(crate) fn libcrux_mldsa_avx2(pk: &[u8], ctx: &[u8], msg: &[u8], sig: &[u8]) -> Option<bool> {
    #[cfg(target_arch = "x86_64")]
    if avx2_available() {
        return Some(mldsa_parts(pk, sig).is_some_and(|(pk, sig)| {
            libcrux_ml_dsa::ml_dsa_44::avx2::verify(&pk, msg, ctx, &sig).is_ok()
        }));
    }
    let _ = (pk, ctx, msg, sig);
    None
}

/// The verdict of every libcrux ML-DSA backend that runs here: portable, then AVX2 if present.
pub(crate) fn libcrux_mldsa_all(pk: &[u8], ctx: &[u8], msg: &[u8], sig: &[u8]) -> Vec<bool> {
    let mut v = vec![libcrux_mldsa_portable(pk, ctx, msg, sig)];
    v.extend(libcrux_mldsa_avx2(pk, ctx, msg, sig));
    v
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

/// The non-canonical cases that a cofactorless verifier accepts: forgeries R = [s]B, S = s under
/// a small-order A, accepted exactly when [k]A is the identity (N5 class (a)).
const REFERENCES_ACCEPT: [&str; 2] = ["A small order 0", "A small order 3"];

/// Each reference's exact verdict on every case in `noncanonical-reject.json` (N1–N5). Kestrel
/// rejects every case (`composite::tests::noncanonical_vectors`).
#[test]
fn noncanonical_rejected_by_references() {
    let v = load("noncanonical-reject.json");
    let (ctx, msg) = (unhex(field(&v, "ctx")), unhex(field(&v, "msg")));
    let mp = ref_m_prime(&ctx, &msg);
    for c in v["cases"].as_array().unwrap() {
        let name = field(c, "name");
        let (pk, sig) = (unhex(field(c, "pk")), unhex(field(c, "sig")));
        let expected = REFERENCES_ACCEPT.contains(&name);
        assert_eq!(reference_verdicts(&pk, &mp, &sig), [expected; 2], "{name}");
        if field(c, "reason") == "small-order A" {
            // The pinned verdict is the cofactorless equation's: accept iff [k]A is the identity.
            let a: [u8; 32] = pk[MLDSA_PK_LEN..].try_into().unwrap();
            let r: [u8; 32] = sig[MLDSA_SIG_LEN..MLDSA_SIG_LEN + 32].try_into().unwrap();
            let a_pt = CompressedEdwardsY(a).decompress().unwrap();
            let k = ed_challenge(&r, &a, &mp);
            assert_eq!((k * a_pt).is_identity(), expected, "{name}");
        }
    }
}

/// libcrux's and aws-lc-rs's composite verdicts, as D1 computes them. aws-lc-rs's ML-DSA takes no
/// context, so both use libcrux for the ML-DSA half, whose backends must agree.
fn reference_verdicts(pk: &[u8], mp: &[u8], sig: &[u8]) -> [bool; 2] {
    let ml = libcrux_mldsa_all(&pk[..MLDSA_PK_LEN], LABEL, mp, &sig[..MLDSA_SIG_LEN]);
    assert!(ml.iter().all(|&v| v == ml[0]), "libcrux backends disagree");
    let (pe, se) = (&pk[MLDSA_PK_LEN..], &sig[MLDSA_SIG_LEN..]);
    [
        ml[0] && libcrux_ed(pe, mp, se),
        ml[0] && awslc_ed(pe, mp, se),
    ]
}

// ---- N5: the classified ZIP-215 differences. ----

/// An Ed25519 signature under the point `a_pt` with secret `secret` (zero for a forgery) and
/// nonce point [r]B + `r_torsion`, for the first r = r0 + i whose cofactorless equation
/// [S]B = R + [k]A holds exactly when `cofactorless` is true. Each i has a 1/8 chance or better.
fn torsion_sig(
    a_pt: EdwardsPoint,
    secret: Scalar,
    r_torsion: EdwardsPoint,
    mp: &[u8],
    cofactorless: bool,
) -> Option<([u8; 32], [u8; 64])> {
    let a_enc = a_pt.compress().to_bytes();
    let r0 = Scalar::from_bytes_mod_order([0x2a; 32]);
    (0..64u64).find_map(|i| {
        let r = r0 + Scalar::from(i);
        let r_pt = r * ED25519_BASEPOINT_POINT + r_torsion;
        let r_enc = r_pt.compress().to_bytes();
        let k = ed_challenge(&r_enc, &a_enc, mp);
        let s = r + k * secret;
        let holds = (s * ED25519_BASEPOINT_POINT - r_pt - k * a_pt).is_identity();
        (holds == cofactorless).then(|| {
            let mut sig = [0u8; 64];
            sig[..32].copy_from_slice(&r_enc);
            sig[32..].copy_from_slice(s.as_bytes());
            (a_enc, sig)
        })
    })
}

fn verdict(accept: bool) -> &'static str {
    if accept { "accept" } else { "reject" }
}

/// The N5 matrix: an honest control and each class with Kestrel's and each reference's verdict.
/// libcrux and aws-lc-rs are both cofactorless, so their verdicts are the same in every case.
fn torsion_json() -> Value {
    let k =
        CompositeSigningKey::from_bytes(&[0x61; 64], CompositePurpose::ValidatorConsensus).unwrap();
    let ctx = crate::context::CompositeContext::new(
        crate::context::CompositeRole::Vote,
        &crate::context::ChainId([0x11; 32]),
    );
    let msg = b"kestrel torsion vector".to_vec();
    let mp = m_prime(LABEL, ctx.as_bytes(), &msg);
    let ml_sig = k.mldsa_sign(&mp, None::<&mut getrandom::SysRng>).unwrap();
    let ml_pk = k.public_key().as_bytes()[..MLDSA_PK_LEN].to_vec();
    let a = ed_scalar(k.ed_seed());
    let (honest, t, none) = (
        a * ED25519_BASEPOINT_POINT,
        EIGHT_TORSION[1],
        EdwardsPoint::identity(),
    );
    let zero = Scalar::zero();
    // (name, A, secret, torsion in R, cofactorless verdict, Kestrel verdict)
    let cases = [
        ("honest control", honest, a, none, true, true),
        ("(a) small-order A, forgery", t, zero, none, true, false),
        (
            "(b) mixed-order A, [k]T not the identity",
            honest + t,
            a,
            none,
            false,
            true,
        ),
        (
            "(b) mixed-order A, [k]T the identity",
            honest + t,
            a,
            none,
            true,
            true,
        ),
        ("(c) R with an order-8 component", honest, a, t, false, true),
        (
            "(b) and (c), torsion does not cancel",
            honest + t,
            a,
            t,
            false,
            true,
        ),
        ("(b) and (c), torsion cancels", honest + t, a, t, true, true),
    ];
    let cases: Vec<Value> = cases
        .iter()
        .map(|&(name, a_pt, secret, r_t, cofactorless, kestrel)| {
            let (a_enc, ed_sig) = torsion_sig(a_pt, secret, r_t, &mp, cofactorless).unwrap();
            let mut pk = ml_pk.clone();
            pk.extend_from_slice(&a_enc);
            let mut sig = ml_sig.to_vec();
            sig.extend_from_slice(&ed_sig);
            json!({
                "name": name, "pk": hex(&pk), "sig": hex(&sig), "kestrel": verdict(kestrel),
                "libcrux": verdict(cofactorless), "aws-lc": verdict(cofactorless),
            })
        })
        .collect();
    json!({
        "source": "Kestrel crypto spec N5: every class where ZIP-215 and cofactorless verifiers differ",
        "ctx": hex(ctx.as_bytes()), "msg": hex(&msg), "cases": cases,
    })
}

#[test]
fn reference_acceptance_matrix() {
    let v = load("ed25519-torsion.json");
    assert_eq!(v, torsion_json(), "vectors drifted from the code");
    let (ctx, msg) = (unhex(field(&v, "ctx")), unhex(field(&v, "msg")));
    let mp = ref_m_prime(&ctx, &msg);
    for c in v["cases"].as_array().unwrap() {
        let (pk, sig) = (unhex(field(c, "pk")), unhex(field(c, "sig")));
        let ours = kestrel_composite(&Input {
            pk: pk.clone(),
            ctx: ctx.clone(),
            msg: msg.clone(),
            sig: sig.clone(),
        });
        let [lc, aws] = reference_verdicts(&pk, &mp, &sig);
        let got = [verdict(ours), verdict(lc), verdict(aws)];
        let want = [field(c, "kestrel"), field(c, "libcrux"), field(c, "aws-lc")];
        assert_eq!(got, want, "{}", field(c, "name"));
    }
}

#[test]
#[ignore = "regenerates the published vectors; run only with a spec change"]
fn regenerate_vectors() {
    store("ed25519-torsion.json", &torsion_json());
}
