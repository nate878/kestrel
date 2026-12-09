//! Tests for SLH-DSA-SHA2-128s (spec H1, H2) and context separation (C2).

use super::*;
use crate::composite::CompositePublicKey;
use crate::composite::tests::key_for;
use crate::context::{ChainId, CompositeContext, CompositeRole, SlhContext, SlhRole};
use crate::testutil::*;
use serde_json::{Value, json};

#[test]
fn acvp_keygen() {
    let v = load("acvp-slhdsa-sha2-128s.json");
    for t in v["keyGen"].as_array().unwrap() {
        let mut seed = unhex(field(t, "skSeed"));
        seed.extend(unhex(field(t, "skPrf")));
        seed.extend(unhex(field(t, "pkSeed")));
        let sk = SlhSigningKey::from_seed(&seed.try_into().unwrap(), SlhPurpose::Release);
        assert_eq!(
            hex(&sk.public_key().as_bytes()),
            field(t, "pk").to_lowercase()
        );
    }
}

#[test]
fn acvp_sigver() {
    let v = load("acvp-slhdsa-sha2-128s.json");
    for t in v["sigVer"].as_array().unwrap() {
        let pk = SlhPublicKey::from_bytes(&unhex(field(t, "pk"))).unwrap();
        let ok = pk
            .verify_raw(
                &unhex(field(t, "context")),
                &unhex(field(t, "message")),
                &unhex(field(t, "signature")),
            )
            .is_ok();
        assert_eq!(ok, t["testPassed"].as_bool().unwrap(), "tcId {}", t["tcId"]);
    }
}

enum Signed {
    Composite(CompositeRole),
    Slh(Option<SlhRole>), // None is trust-update
}

fn roles() -> Vec<Signed> {
    vec![
        Signed::Composite(CompositeRole::Tx),
        Signed::Composite(CompositeRole::Vote),
        Signed::Composite(CompositeRole::Handshake),
        Signed::Composite(CompositeRole::PaymentRequest),
        Signed::Slh(Some(SlhRole::AuthorityRotate)),
        Signed::Slh(Some(SlhRole::Checkpoint)),
        Signed::Slh(None),
    ]
}

const CHAIN: ChainId = ChainId([0x44; 32]);
const OTHER_CHAIN: ChainId = ChainId([0x45; 32]);
const MSG: &[u8] = b"kestrel context separation";

fn composite_ctxs(role: CompositeRole) -> Vec<CompositeContext> {
    vec![
        CompositeContext::new(role, &CHAIN),
        CompositeContext::new(role, &OTHER_CHAIN),
        CompositeContext::with_version(role, &CHAIN, 2),
    ]
}

/// The purpose whose key signs `ctx`'s role (spec C3).
fn purpose_of(ctx: &SlhContext) -> SlhPurpose {
    *SlhPurpose::ALL
        .iter()
        .find(|p| p.allows(ctx.role()))
        .unwrap()
}

#[test]
fn key_purpose_enforced() {
    let contexts = [
        SlhContext::new(SlhRole::AuthorityRotate, &CHAIN),
        SlhContext::new(SlhRole::Checkpoint, &CHAIN),
        SlhContext::trust_update(),
    ];
    for purpose in SlhPurpose::ALL {
        let k = SlhSigningKey::from_seed(&[0x61; KEY_SEED_LEN], purpose);
        for ctx in &contexts {
            let allowed = purpose.allows(ctx.role());
            // Refusals are checked before any slow signing.
            if !allowed {
                assert_eq!(k.sign(ctx, MSG).unwrap_err().kind(), "key purpose");
            }
            let n = SlhPurpose::ALL
                .iter()
                .filter(|p| p.allows(ctx.role()))
                .count();
            assert_eq!(n, 1, "{}", ctx.role());
        }
    }
    // The role table: recovery signs nothing yet; every other purpose signs exactly one role.
    assert!(
        contexts
            .iter()
            .all(|c| !SlhPurpose::AccountRecovery.allows(c.role()))
    );
    assert!(SlhPurpose::ValidatorAuthority.allows("authority-rotate"));
    assert!(SlhPurpose::Checkpoint.allows("checkpoint"));
    assert!(SlhPurpose::Release.allows("trust-update"));
}

fn slh_ctx(role: Option<SlhRole>, chain: &ChainId, version: u16) -> SlhContext {
    match role {
        Some(r) => SlhContext::with_version(r, chain, version),
        None => SlhContext::trust_update_with_version(version),
    }
}

/// Every context any signature in the vector set could be replayed under.
fn all_contexts() -> (Vec<CompositeContext>, Vec<SlhContext>) {
    let mut c = Vec::new();
    let mut s = Vec::new();
    for r in roles() {
        match r {
            Signed::Composite(role) => c.extend(composite_ctxs(role)),
            Signed::Slh(role) => {
                s.push(slh_ctx(role, &CHAIN, 1));
                s.push(slh_ctx(role, &OTHER_CHAIN, 1));
                s.push(slh_ctx(role, &CHAIN, 2));
            }
        }
    }
    // trust-update has no chain, so its two chain variants are one context.
    s.dedup_by(|a, b| a.as_bytes() == b.as_bytes());
    (c, s)
}

#[test]
fn context_separation() {
    let v = load("context-separation.json");
    let (cctx, sctx) = all_contexts();
    for (e, r) in v["entries"].as_array().unwrap().iter().zip(roles()) {
        let pk = unhex(field(e, "pk"));
        let sig = unhex(field(e, "sig"));
        let own = unhex(field(e, "ctx"));
        let mut accepted = 0;
        match r {
            Signed::Composite(_) => {
                let pk = CompositePublicKey::from_bytes(&pk).unwrap();
                for c in &cctx {
                    if pk.verify(c, MSG, &sig).is_ok() {
                        assert_eq!(c.as_bytes(), own.as_slice());
                        accepted += 1;
                    }
                }
            }
            Signed::Slh(_) => {
                let pk = SlhPublicKey::from_bytes(&pk).unwrap();
                for c in &sctx {
                    if pk.verify(c, MSG, &sig).is_ok() {
                        assert_eq!(c.as_bytes(), own.as_slice());
                        accepted += 1;
                    }
                }
            }
        }
        assert_eq!(accepted, 1, "{}", field(e, "role"));
    }
}

#[test]
fn slh_mutations_rejected() {
    let v = load("context-separation.json");
    let e = &v["entries"][4];
    let pk = SlhPublicKey::from_bytes(&unhex(field(e, "pk"))).unwrap();
    let ctx = SlhContext::new(SlhRole::AuthorityRotate, &CHAIN);
    let sig = unhex(field(e, "sig"));
    pk.verify(&ctx, MSG, &sig).unwrap();
    // R (0..16), the FORS signature (16..2,928) and the hypertree signature (2,928..7,856).
    for pos in (0..SIGNATURE_LEN)
        .step_by(97)
        .chain([0, 15, 16, 2927, 2928, SIGNATURE_LEN - 1])
    {
        for bit in [0, 7] {
            let mut bad = sig.clone();
            bad[pos] ^= 1 << bit;
            assert_eq!(
                pk.verify(&ctx, MSG, &bad),
                Err(Error::SlhRejected),
                "byte {pos} bit {bit}"
            );
        }
    }
    assert!(matches!(
        pk.verify(&ctx, MSG, &sig[1..]),
        Err(Error::Length { .. })
    ));
}

#[test]
fn debug_is_redacted() {
    let k = SlhSigningKey::from_seed(&[0xab; KEY_SEED_LEN], SlhPurpose::Checkpoint);
    assert_eq!(format!("{k:?}"), "SlhSigningKey([redacted])");
}

/// Signs with SLH-DSA, which takes seconds in a debug build: generated once, checked by
/// `context_separation` and by `slh_signing_is_deterministic` (release builds).
fn context_separation_json() -> Value {
    let entries: Vec<Value> = roles()
        .into_iter()
        .enumerate()
        .map(|(i, r)| match r {
            Signed::Composite(role) => {
                let k = key_for(&[i as u8 + 0x50; 64], role);
                let ctx = CompositeContext::new(role, &CHAIN);
                let sig = k.sign_deterministic(&ctx, MSG).unwrap();
                json!({"role": format!("{role:?}"), "pk": hex(k.public_key().as_bytes()), "ctx": hex(ctx.as_bytes()), "msg": hex(MSG), "sig": hex(&sig)})
            }
            Signed::Slh(role) => {
                let ctx = slh_ctx(role, &CHAIN, 1);
                let k = SlhSigningKey::from_seed(&[i as u8 + 0x50; KEY_SEED_LEN], purpose_of(&ctx));
                let sig = k.sign(&ctx, MSG).unwrap();
                let name = role.map_or("TrustUpdate".to_string(), |r| format!("{r:?}"));
                json!({"role": name, "key_seed": hex(&[i as u8 + 0x50; KEY_SEED_LEN]), "pk": hex(&k.public_key().as_bytes()), "ctx": hex(ctx.as_bytes()), "msg": hex(MSG), "sig": hex(&sig)})
            }
        })
        .collect();
    json!({
        "source": "Kestrel crypto spec C2, H1: one signature per role; each verifies only under its own role, chain and version",
        "entries": entries,
    })
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "SLH-DSA signing is slow without optimization"
)]
fn slh_signing_is_deterministic() {
    assert_eq!(
        load("context-separation.json"),
        context_separation_json(),
        "vectors drifted"
    );
}

#[test]
#[ignore = "regenerates the published vectors; run only with a spec change"]
fn regenerate_vectors() {
    store("context-separation.json", &context_separation_json());
}
