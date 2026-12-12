//! The published vectors `vectors/proof-frames.json` (wallet-trust, Proof request and reply):
//! each request kind, the dropped and `invalid` requests of P2, each status, a bundle present
//! and omitted, and a terminal anchor with its committee record. The proofs are the node's
//! own (from the proof fixtures); the finalizations and committee records are placeholders
//! of the right shape, since these vectors are for the frame layer only (E4 has its own).

use super::*;
use crate::proof::fixtures::*;
use commonware_cryptography::sha256::Digest;
use commonware_runtime::Supervisor as _;
use serde_json::{Value as Json, json};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/proof-frames.json");

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::State => "state",
        Kind::Receipt => "receipt",
    }
}

fn request_case(description: &str, frame: &[u8]) -> Json {
    json!({ "description": description, "request": hex(frame), "expect": check_request(frame) })
}

fn reply_case(description: &str, kind: Kind, frame: &[u8]) -> Json {
    json!({
        "description": description,
        "reply": hex(frame),
        "kind": kind_name(kind),
        "expect": check_reply(frame, kind),
    })
}

fn check_request(frame: &[u8]) -> Json {
    match Request::decode(frame) {
        Err(RequestError::Dropped) => json!({ "dropped": true }),
        Err(RequestError::Invalid { id }) => json!({ "invalid": id }),
        Ok(r) => {
            let query = match r.query {
                Query::State { account } => json!({ "state": hex(account.as_ref()) }),
                Query::Receipt { height, index } => {
                    json!({ "receipt": { "height": height, "index": index } })
                }
            };
            json!({ "id": r.id, "held": hex(&r.held.0), "query": query })
        }
    }
}

fn check_reply(frame: &[u8], kind: Kind) -> Json {
    let reply = match Reply::decode(frame, kind) {
        Ok(reply) => reply,
        Err(e) => return json!({ "error": format!("{e}") }),
    };
    let status = match reply.status {
        Status::Invalid => json!("invalid"),
        Status::Expired => json!("expired"),
        Status::Busy => json!("busy"),
        Status::Proof { proof, bundle } => json!({
            "proof": hex(&proof),
            "bundle": bundle.map(|b| json!({
                "header": hex(&b.header),
                "committee": b.committee.as_deref().map(hex),
                "finalization": hex(&b.finalization),
            })),
        }),
    };
    json!({ "id": reply.id, "status": status })
}

fn terminal_header() -> Vec<u8> {
    let mut header = header(12, &Digest::from([1; 32]), &Digest::from([2; 32]), 249);
    header[217..249].copy_from_slice(&[0xc0; 32]);
    header
}

fn generate() -> Vec<Json> {
    let (receipt, anchor) = kind0(9, 1);
    let receipt = receipt.encode().unwrap();
    let state = run(|ctx| async move {
        let (proof, _) = state_proof(ctx.child("s"), "frames", &[1, 2, 3], 2).await;
        proof.encode().unwrap()
    });
    let named = anchor.digest;
    let state_request = Request {
        id: 1,
        held: Digest::from([0; 32]),
        query: Query::State { account: key(2) },
    };
    let receipt_request = Request {
        id: 2,
        held: named,
        query: Query::Receipt {
            height: 9,
            index: 1,
        },
    };
    let s = state_request.encode();
    let r = receipt_request.encode();
    let mut foreign = r.clone();
    foreign[0] = 0x02;
    let mut unknown_kind = s.clone();
    unknown_kind[37] = 2;
    let mut cases = vec![
        request_case("A state proof for one account, no anchor held.", &s),
        request_case("Receipt 1 of block 9, holding block 9's anchor.", &r),
        request_case("Four bytes: no id to answer, dropped.", &r[..4]),
        request_case("Version 0x02: dropped.", &foreign),
        request_case("A state request one byte short: invalid.", &s[..69]),
        request_case(
            "A receipt request with a trailing byte: invalid.",
            &[&r[..], &[0]].concat(),
        ),
        request_case("An unknown kind: invalid.", &unknown_kind),
    ];
    let reply = |id, status| Reply { id, status };
    let bundle = |header: Vec<u8>, committee: Option<Vec<u8>>| Bundle {
        header,
        committee,
        finalization: vec![0xf1; 64],
    };
    for (description, kind, r) in [
        ("Invalid.", Kind::State, reply(1, Status::Invalid)),
        ("Expired.", Kind::Receipt, reply(2, Status::Expired)),
        ("Busy.", Kind::Receipt, reply(2, Status::Busy)),
        (
            "A state proof with its anchor bundle.",
            Kind::State,
            reply(
                1,
                Status::Proof {
                    proof: state,
                    bundle: Some(bundle(terminal_header()[..249].to_vec(), None)),
                },
            ),
        ),
        (
            "A receipt proof with the bundle omitted: the request named its anchor.",
            Kind::Receipt,
            reply(
                2,
                Status::Proof {
                    proof: receipt.clone(),
                    bundle: None,
                },
            ),
        ),
        (
            "A receipt proof anchored at a terminal header, with its committee record.",
            Kind::Receipt,
            reply(
                2,
                Status::Proof {
                    proof: receipt,
                    bundle: Some(bundle(terminal_header(), Some(vec![0xc1; 19 + 1_354 * 4]))),
                },
            ),
        ),
    ] {
        cases.push(reply_case(description, kind, &r.encode(kind).unwrap()));
    }
    let mut over = vec![VERSION, 0, 0, 0, 3, 3];
    over.resize(REPLY_MAX + 1, 0);
    let mut case = reply_case(
        "One byte over the cap: refused before decoding.",
        Kind::State,
        &over,
    );
    // The frame's bytes are not stored, only its length.
    case["reply"] = json!(null);
    case["reply_len"] = json!(over.len());
    cases.push(case);
    cases
}

/// The stored vectors are exactly what is generated, and the decoders give each its outcome.
#[test]
fn frame_vectors() {
    let fresh = Json::Array(generate());
    let stored: Json = serde_json::from_str(&std::fs::read_to_string(FILE).unwrap()).unwrap();
    assert_eq!(stored, fresh);
    for case in stored.as_array().unwrap() {
        let got = if let Some(frame) = case["request"].as_str() {
            check_request(&unhex(frame))
        } else {
            let kind = match case["kind"].as_str().unwrap() {
                "state" => Kind::State,
                _ => Kind::Receipt,
            };
            let frame = match case["reply"].as_str() {
                Some(frame) => unhex(frame),
                None => {
                    let mut over = vec![VERSION, 0, 0, 0, 3, 3];
                    over.resize(case["reply_len"].as_u64().unwrap() as usize, 0);
                    over
                }
            };
            check_reply(&frame, kind)
        };
        assert_eq!(got, case["expect"], "{}", case["description"]);
    }
}

#[test]
#[ignore = "regenerates vectors/proof-frames.json; run only with a spec change"]
fn regenerate_frame_vectors() {
    let all = Json::Array(generate());
    std::fs::write(FILE, serde_json::to_string_pretty(&all).unwrap() + "\n").unwrap();
}
