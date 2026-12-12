//! A block's context is canonical only if Commonware's encoding reproduces its bytes (protocol
//! P1).

use commonware_codec::Encode;
use commonware_consensus::simplex::types::Context;
use commonware_consensus::types::View;
use commonware_cryptography::sha256::Digest as Sha256Digest;

use super::{pool, round};
use crate::context::{ContextError, canonical_context};
use crate::key::ValidatorKey;

type Ctx = Context<Sha256Digest, ValidatorKey>;

fn context() -> Ctx {
    Context {
        round: round(3, 300),
        leader: pool()[2].key.clone(),
        parent: (View::new(299), Sha256Digest([0x5a; 32])),
    }
}

#[test]
fn context_round_trips() {
    let bytes = context().encode().to_vec();
    let decoded = canonical_context::<Ctx>(&bytes).unwrap();
    assert_eq!(decoded, context());
    assert_eq!(decoded.encode().to_vec(), bytes);
}

/// An overlong varint, a trailing byte, a cut and no bytes at all are each refused.
#[test]
fn context_noncanonical_rejected() {
    let bytes = context().encode().to_vec();
    // The epoch, 3, is the first varint: one byte, 0x03. Spelled 0x83 0x00 it is overlong.
    assert_eq!(bytes[0], 0x03);
    let mut overlong = vec![0x83, 0x00];
    overlong.extend_from_slice(&bytes[1..]);
    let mut trailing = bytes.clone();
    trailing.push(0);
    for bad in [
        overlong,
        trailing,
        bytes[..bytes.len() - 1].to_vec(),
        Vec::new(),
    ] {
        assert!(matches!(
            canonical_context::<Ctx>(&bad),
            Err(ContextError::Decode(_) | ContextError::NotCanonical)
        ));
    }
}
