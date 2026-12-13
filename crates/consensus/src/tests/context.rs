//! A block's context is canonical only if Commonware's encoding reproduces its bytes (protocol
//! P1). The parent is Commonware's coded commitment, as a real block's context names it.

use commonware_codec::Encode;
use commonware_coding::{Config as CodingConfig, ReedSolomon};
use commonware_consensus::simplex::types::Context;
use commonware_consensus::types::View;
use commonware_consensus::types::coding::Commitment;
use commonware_cryptography::sha256::Digest as Sha256Digest;
use commonware_cryptography::{Digestible, Sha256};
use commonware_utils::NZU16;

use serde_json::{Value, json};

use super::vectors::{hex, unhex};
use super::{pool, round};
use crate::context::{ContextError, canonical_context};
use crate::key::ValidatorKey;

/// A stand-in block type: the commitment only needs its digest type.
#[derive(Clone)]
struct Body;

impl Digestible for Body {
    type Digest = Sha256Digest;

    fn digest(&self) -> Sha256Digest {
        Sha256Digest([0; 32])
    }
}

type Commit = Commitment<Body, ReedSolomon<Sha256>, Sha256>;

fn context() -> Context<Commit, ValidatorKey> {
    let config = CodingConfig {
        minimum_shards: NZU16!(2),
        extra_shards: NZU16!(5),
    };
    let parent = Commit::from((
        Sha256Digest([0x5a; 32]),
        Sha256Digest([0x5b; 32]),
        Sha256Digest([0x5c; 32]),
        config,
    ));
    Context {
        round: round(3, 300),
        leader: pool()[2].key.clone(),
        parent: (View::new(299), parent),
    }
}

#[test]
fn context_round_trips() {
    let bytes = context().encode().to_vec();
    let decoded = canonical_context::<Commit>(&bytes).unwrap();
    assert_eq!(decoded, context());
    assert_eq!(decoded.encode().to_vec(), bytes);
}

const VECTOR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/block-context.json");

/// The refusals: an overlong varint, a trailing byte, a cut, no bytes at all and a commitment
/// whose coding configuration has zero shards.
fn rejections() -> Vec<(&'static str, Vec<u8>)> {
    let bytes = context().encode().to_vec();
    // The epoch, 3, is the first varint: one byte, 0x03. Spelled 0x83 0x00 it is overlong.
    assert_eq!(bytes[0], 0x03);
    let mut overlong = vec![0x83, 0x00];
    overlong.extend_from_slice(&bytes[1..]);
    let mut trailing = bytes.clone();
    trailing.push(0);
    // The coding configuration is the commitment's last 4 bytes, the context's last 4.
    let mut zero_shards = bytes.clone();
    let n = zero_shards.len();
    zero_shards[n - 4..].fill(0);
    vec![
        ("overlong-varint", overlong),
        ("trailing-byte", trailing),
        ("cut", bytes[..bytes.len() - 1].to_vec()),
        ("empty", Vec::new()),
        ("zero-shards", zero_shards),
    ]
}

#[test]
fn context_noncanonical_rejected() {
    for (name, bad) in rejections() {
        assert!(
            matches!(
                canonical_context::<Commit>(&bad),
                Err(ContextError::Decode(_) | ContextError::NotCanonical)
            ),
            "{name}"
        );
    }
}

fn context_vector() -> Value {
    let rejected: Vec<Value> = rejections()
        .into_iter()
        .map(|(name, bad)| {
            let error = canonical_context::<Commit>(&bad).unwrap_err();
            json!({ "name": name, "context": hex(&bad), "error": format!("{error:?}") })
        })
        .collect();
    json!({
        "description": "Protocol spec P1, a block's context: Commonware's encoding of a \
            simplex::Context (round (3, 300), pool key 2 as leader, parent view 299 and a coded \
            commitment: digests 0x5a, 0x5b and 0x5c repeated, 2 minimum and 5 extra shards), \
            canonical only if it re-encodes to its own bytes. Then one refusal each.",
        "context": hex(&context().encode()),
        "rejected": rejected,
    })
}

/// The published context decodes and re-encodes to itself, and every refusal is refused.
#[test]
fn context_vector_matches() {
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(VECTOR).unwrap()).unwrap();
    assert_eq!(stored, context_vector());
    let bytes = unhex(stored["context"].as_str().unwrap());
    assert_eq!(canonical_context::<Commit>(&bytes).unwrap(), context());
}

#[test]
#[ignore = "regenerates vectors/block-context.json; run only with a spec change"]
fn regenerate_vectors() {
    std::fs::write(
        VECTOR,
        serde_json::to_string_pretty(&context_vector()).unwrap() + "\n",
    )
    .unwrap();
}

/// BV1's context items (execution spec): one refusal each, and the leader for a valid context.
#[test]
fn context_check_refuses_each_item() {
    use crate::context::{ContextReject, check};
    use crate::finalization::CodedCommitment;
    use crate::leader::Schedule;

    let schedule = Schedule::new(&super::committee(&[3, 3, 3, 4]));
    let parent_block = Sha256Digest([0x5a; 32]);
    let config = CodingConfig {
        minimum_shards: NZU16!(1),
        extra_shards: NZU16!(1),
    };
    let commitment = |block| {
        CodedCommitment::from((
            block,
            Sha256Digest([0x5b; 32]),
            Sha256Digest([0x5c; 32]),
            config,
        ))
    };
    let build = |epoch, view, leader: &ValidatorKey, parent| {
        Context {
            round: round(epoch, view),
            leader: leader.clone(),
            parent: (View::new(view - 1), commitment(parent)),
        }
        .encode()
        .to_vec()
    };
    let leader = schedule.leader(round(0, 5)).unwrap().clone();
    let other = pool()
        .iter()
        .map(|p| p.key.clone())
        .find(|k| *k != leader)
        .unwrap();
    let good = build(0, 5, &leader, parent_block);
    assert_eq!(check(&good, 0, &parent_block, &schedule).unwrap(), &leader);
    let mut trailing = good.clone();
    trailing.push(0);
    let cases = [
        ("trailing", trailing),
        (
            "epoch",
            build(1, 5, schedule.leader(round(1, 5)).unwrap(), parent_block),
        ),
        ("leader", build(0, 5, &other, parent_block)),
        ("parent", build(0, 5, &leader, Sha256Digest([0x5d; 32]))),
    ];
    for (what, bytes) in cases {
        let verdict = check(&bytes, 0, &parent_block, &schedule);
        let ok = matches!(
            (what, &verdict),
            ("trailing", Err(ContextReject::Context(_)))
                | ("epoch", Err(ContextReject::Epoch))
                | ("leader", Err(ContextReject::Leader))
                | ("parent", Err(ContextReject::Parent))
        );
        assert!(ok, "{what}: {verdict:?}");
    }
}
