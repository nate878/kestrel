//! The published vectors `vectors/proof-frames.json` (wallet-trust, Proof request and reply):
//! each request kind, the dropped and `invalid` requests of P2, each status, a bundle present
//! and omitted, and a terminal anchor with its committee record. The proofs are the node's
//! own (from the proof fixtures), and each verifies against the anchor it is sent with or
//! names. The finalizations and committee records are placeholders of the right shape: these
//! vectors are for the frame layer only (E4 has its own).

use super::*;
use crate::proof::fixtures::*;
use commonware_cryptography::sha256::Digest;
use commonware_runtime::Supervisor as _;
use kestrel_execution::store::Header;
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

/// HeaderV1 offsets of `state_root` and `next_committee`.
const STATE_ROOT_AT: usize = 153;
const NEXT_COMMITTEE_AT: usize = 217;

/// A state proof for account 2, and a header whose `state_root` commits to it.
fn state_with_anchor() -> (Vec<u8>, Vec<u8>) {
    let (proof, state_root) =
        run(|ctx| async move { state_proof(ctx.child("s"), "frames", &[1, 2, 3], 2).await });
    let mut anchor = header(12, &Digest::from([1; 32]), &Digest::from([2; 32]), 249);
    anchor[STATE_ROOT_AT..STATE_ROOT_AT + 32].copy_from_slice(&state_root.0);
    let checked = Header::decode(&anchor).unwrap();
    let bytes = proof.encode().unwrap();
    assert!(proof.verify(&checked.state_root, &key(2)).is_ok());
    (bytes, anchor)
}

/// A kind-0 proof of receipt 1 of block 12, a terminal header: it is its own anchor.
fn terminal_receipt() -> (Vec<u8>, Vec<u8>) {
    let (mut proof, _) = kind0(12, 1);
    proof.header[NEXT_COMMITTEE_AT..NEXT_COMMITTEE_AT + 32].copy_from_slice(&[0xc0; 32]);
    let anchor = Header::decode(&proof.header).unwrap();
    assert!(proof.verify(&anchor, 12, 1).is_ok());
    (proof.encode().unwrap(), proof.header)
}

fn generate() -> Vec<Json> {
    let (receipt, anchor) = kind0(9, 1);
    // The omitted bundle's proof verifies against the anchor the request names.
    assert!(receipt.verify(&anchor, 9, 1).is_ok());
    let receipt = receipt.encode().unwrap();
    let (state, state_anchor) = state_with_anchor();
    let (terminal, terminal_anchor) = terminal_receipt();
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
    let terminal_request = Request {
        id: 3,
        held: Digest::from([0; 32]),
        query: Query::Receipt {
            height: 12,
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
        request_case(
            "Receipt 1 of block 12, a terminal header; no anchor held.",
            &terminal_request.encode(),
        ),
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
                    bundle: Some(bundle(state_anchor, None)),
                },
            ),
        ),
        (
            "A receipt proof with the bundle omitted: the request named its anchor.",
            Kind::Receipt,
            reply(
                2,
                Status::Proof {
                    proof: receipt,
                    bundle: None,
                },
            ),
        ),
        (
            "A receipt proof anchored at a terminal header, with its committee record.",
            Kind::Receipt,
            reply(
                3,
                Status::Proof {
                    proof: terminal,
                    bundle: Some(bundle(terminal_anchor, Some(vec![0xc1; 19 + 1_354 * 4]))),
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
