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

/// An overlong varint, a trailing byte, a cut, no bytes at all and a commitment whose coding
/// configuration has zero shards are each refused.
#[test]
fn context_noncanonical_rejected() {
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
    let cut = bytes[..bytes.len() - 1].to_vec();
    for bad in [overlong, trailing, cut, Vec::new(), zero_shards] {
        assert!(matches!(
            canonical_context::<Commit>(&bad),
            Err(ContextError::Decode(_) | ContextError::NotCanonical)
        ));
    }
}
