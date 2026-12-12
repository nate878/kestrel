//! The published vectors `vectors/state-proof-*.json` (wallet-trust S1) and
//! `vectors/receipt-proof-*.json` (H1), generated from the node's own stores. Each names its
//! expected outcome by construction; the tests check that the stored files equal a fresh
//! generation and that the verifier gives every expected outcome.

use super::fixtures::*;
use super::{Anchor, Body, Error, ReceiptProof, StateProof};
use commonware_cryptography::sha256::Digest;
use commonware_runtime::Supervisor as _;
use kestrel_execution::state::Key;
use kestrel_protocol::{header::Header, state::scheme1};
use serde_json::{Value as Json, json};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors");

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn error_name(e: &Error) -> &'static str {
    match e {
        Error::TooLarge { .. } => "too_large",
        Error::Malformed(_) => "malformed",
        Error::Scheme(_) => "scheme",
        Error::Account => "account",
        Error::StateRoot => "state_root",
        Error::Anchor => "anchor",
        Error::Proof => "proof",
        Error::Block => "block",
    }
}

fn error(name: &str) -> Json {
    json!({ "error": name })
}

fn state_case(
    description: &str,
    proof: &[u8],
    state_root: &Digest,
    account: &Key,
    expect: Json,
) -> Json {
    json!({
        "description": description,
        "proof": hex(proof),
        "state_root": hex(state_root),
        "account": hex(account),
        "expect": expect,
    })
}

async fn state_vectors(ctx: Ctx) -> Vec<(&'static str, Json)> {
    let ids = [0, 1, 2, 3, 4, 5];
    let (present, root) = state_proof(ctx.child("p"), "v_present", &ids, 3).await;
    let bytes = present.encode().unwrap();
    let value = json!({ "value": hex(&value(3)) });
    let absent = json!({ "absent": true });
    let mut out = vec![(
        "present",
        state_case(
            "Account 3 of six holds its balance.",
            &bytes,
            &root,
            &key(3),
            value,
        ),
    )];
    for (name, prefix, ids, description) in [
        (
            "absent-between",
            "v_between",
            &ids[..],
            "Account 9 lies between two of six accounts.",
        ),
        (
            "absent-one-key",
            "v_one",
            &[0][..],
            "Account 9 is absent beside the only key (cyclic span).",
        ),
        (
            "absent-empty",
            "v_empty",
            &[][..],
            "Account 9 is absent from an empty database (Commit proof).",
        ),
    ] {
        let (p, r) = state_proof(ctx.child(prefix), prefix, ids, 9).await;
        out.push((
            name,
            state_case(
                description,
                &p.encode().unwrap(),
                &r,
                &key(9),
                absent.clone(),
            ),
        ));
    }
    let mut scheme2 = bytes.clone();
    scheme2[2] = 0x02;
    out.push((
        "wrong-scheme",
        state_case(
            "Scheme 2 is unknown.",
            &scheme2,
            &root,
            &key(3),
            error("scheme"),
        ),
    ));
    let other = scheme1(&Digest::from(h("other", 0)));
    out.push((
        "wrong-root",
        state_case(
            "The header's state_root is another root.",
            &bytes,
            &other,
            &key(3),
            error("state_root"),
        ),
    ));
    out.push((
        "wrong-key",
        state_case(
            "The proof is for account 3; account 4 was asked for.",
            &bytes,
            &root,
            &key(4),
            error("account"),
        ),
    ));
    let mut tampered = present.clone();
    if let Body::Present { value, .. } = &mut tampered.body {
        value[0] ^= 1;
    }
    out.push((
        "tampered-value",
        state_case(
            "The value's first byte is flipped.",
            &tampered.encode().unwrap(),
            &root,
            &key(3),
            error("proof"),
        ),
    ));
    out
}

fn check_state(v: &Json) -> Json {
    let digest =
        |f: &str| Digest::from(<[u8; 32]>::try_from(unhex(v[f].as_str().unwrap())).unwrap());
    let account = Key::new(<[u8; 32]>::try_from(unhex(v["account"].as_str().unwrap())).unwrap());
    let result = StateProof::decode(&unhex(v["proof"].as_str().unwrap()))
        .and_then(|p| p.verify(&digest("state_root"), &account));
    match result {
        Ok(Some(value)) => json!({ "value": hex(&value) }),
        Ok(None) => json!({ "absent": true }),
        Err(e) => error(error_name(&e)),
    }
}

/// A case asking for the proved block's own height.
fn receipt_case(description: &str, proof: &ReceiptProof, anchor: &[u8], expect: Json) -> Json {
    let asked = Header::decode(&proof.header).unwrap().height;
    receipt_case_asked(description, proof, anchor, asked, expect)
}

fn receipt_case_asked(
    description: &str,
    proof: &ReceiptProof,
    anchor: &[u8],
    asked: u64,
    expect: Json,
) -> Json {
    json!({
        "description": description,
        "proof": hex(&proof.encode().unwrap()),
        "anchor_header": hex(anchor),
        "requested_height": asked,
        "expect": expect,
    })
}

fn verified(proof: &ReceiptProof, height: u64) -> Json {
    json!({ "receipt": hex(&proof.receipt), "index": proof.index, "height": height })
}

async fn receipt_vectors(ctx: Ctx) -> Vec<(&'static str, Json)> {
    let (k0, _) = kind0(9, 1);
    let (k1, a1) = kind1(ctx.child("k1"), "v_kind1", 6, 1, 13).await;
    let a1_bytes = header(
        13,
        &kestrel_protocol::receipts::root(&[]),
        &a1.history_root,
        a1_len(),
    );
    assert_eq!(Header::decode(&a1_bytes).unwrap(), a1);
    let mut out = vec![
        (
            "kind0",
            receipt_case(
                "Receipt 1 of block 9; block 9 is the anchor.",
                &k0,
                &k0.header,
                verified(&k0, 9),
            ),
        ),
        (
            "kind1",
            receipt_case(
                "Receipt 1 of block 6 through the history of an anchor at 13.",
                &k1,
                &a1_bytes,
                verified(&k1, 6),
            ),
        ),
    ];
    let mut p = k0.clone();
    p.index = 2;
    out.push((
        "wrong-index",
        receipt_case(
            "Receipt 1's branch, claimed at index 2.",
            &p,
            &k0.header,
            error("proof"),
        ),
    ));
    let mut p = k0.clone();
    p.receipt[1] ^= 1;
    out.push((
        "tampered-receipt",
        receipt_case(
            "The first byte of the receipt's tx_id is flipped.",
            &p,
            &k0.header,
            error("proof"),
        ),
    ));
    out.push((
        "another-block",
        receipt_case_asked(
            "A valid proof for block 6, but block 7 was asked for.",
            &k1,
            &a1_bytes,
            7,
            error("block"),
        ),
    ));
    let (_, other) = kind0(8, 0);
    let other_bytes = kind0(8, 0).0.header;
    assert_eq!(Header::decode(&other_bytes).unwrap(), other);
    out.push((
        "wrong-anchor",
        receipt_case(
            "A kind-0 proof for block 9 against an anchor at block 8.",
            &k0,
            &other_bytes,
            error("anchor"),
        ),
    ));
    let mut p = k1.clone();
    if let Anchor::History { mmr_leaves, .. } = &mut p.anchor {
        *mmr_leaves = 12;
    }
    out.push((
        "kind1-wrong-leaves",
        receipt_case(
            "mmr_leaves 12 is not the anchor's height 13.",
            &p,
            &a1_bytes,
            error("anchor"),
        ),
    ));
    let mut p = k1.clone();
    if let Anchor::History { digests, .. } = &mut p.anchor {
        digests[0] = Digest::from(h("x", 0));
    }
    out.push((
        "kind1-tampered-branch",
        receipt_case(
            "The first MMR digest is replaced.",
            &p,
            &a1_bytes,
            error("proof"),
        ),
    ));
    out
}

/// The anchor at 13 in [`kind1`] is a bare HeaderV1 prefix.
fn a1_len() -> usize {
    kestrel_protocol::header::HEADER_PREFIX
}

fn check_receipt(v: &Json) -> Json {
    let anchor = Header::decode(&unhex(v["anchor_header"].as_str().unwrap())).unwrap();
    match ReceiptProof::decode(&unhex(v["proof"].as_str().unwrap()))
        .and_then(|p| p.verify(&anchor, v["requested_height"].as_u64().unwrap(), p.index))
    {
        Ok(r) => json!({ "receipt": hex(&r.receipt), "index": r.index, "height": r.height }),
        Err(e) => error(error_name(&e)),
    }
}

fn path(family: &str, name: &str) -> String {
    format!("{DIR}/{family}-proof-{name}.json")
}

fn generate() -> Vec<(String, Json)> {
    run(|ctx| async move {
        let mut all: Vec<(String, Json)> = state_vectors(ctx.child("s"))
            .await
            .into_iter()
            .map(|(n, v)| (path("state", n), v))
            .collect();
        all.extend(
            receipt_vectors(ctx.child("r"))
                .await
                .into_iter()
                .map(|(n, v)| (path("receipt", n), v)),
        );
        all
    })
}

/// S1, H1: the stored vectors are exactly what the stores generate, and the verifier gives each
/// its expected outcome.
#[test]
fn proof_vectors() {
    let all = generate();
    assert_eq!(all.len(), 16);
    for (file, fresh) in all {
        let stored: Json =
            serde_json::from_str(&std::fs::read_to_string(&file).expect(&file)).unwrap();
        assert_eq!(stored, fresh, "{file}");
        let got = if file.contains("/state-") {
            check_state(&stored)
        } else {
            check_receipt(&stored)
        };
        assert_eq!(got, stored["expect"], "{file}");
    }
}

#[test]
#[ignore = "regenerates vectors/*-proof-*.json; run only with a spec change"]
fn regenerate_vectors() {
    for (file, v) in generate() {
        std::fs::write(file, serde_json::to_string_pretty(&v).unwrap() + "\n").unwrap();
    }
}
