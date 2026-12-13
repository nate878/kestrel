//! Genesis's fixed context and coding commitment (protocol spec, Block: Genesis).

use commonware_consensus::marshal::coding::types::hash_context;
use commonware_consensus::types::{Round, View};
use commonware_cryptography::Sha256;
use commonware_cryptography::sha256::Digest;

use super::pool;
use crate::finalization::{AnyBlock, CodedCommitment};
use crate::genesis::{GENESIS_CODING, genesis_commitment, genesis_context};

/// The context is round (0, 0), the first member as leader, and as parent view 0 with three
/// zero digests and the one-plus-one coding; the commitment is the genesis digest twice, that
/// context's hash, and the same coding.
#[test]
fn genesis_commitment_fields() {
    let first = &pool()[0].key;
    let digest = Digest::from([0x5a; 32]);
    let zero = Digest::from([0; 32]);

    let context = genesis_context::<AnyBlock>(first);
    assert_eq!(context.round, Round::zero());
    assert_eq!(&context.leader, first);
    let parent = CodedCommitment::from((zero, zero, zero, GENESIS_CODING));
    assert_eq!(context.parent, (View::zero(), parent));

    let commitment: CodedCommitment = genesis_commitment::<AnyBlock>(digest, first);
    assert_eq!(commitment.block(), digest);
    assert_eq!(commitment.root(), digest);
    assert_eq!(commitment.context(), hash_context::<Sha256, _>(&context));
    assert_eq!(commitment.config(), GENESIS_CODING);
    assert_eq!(GENESIS_CODING.minimum_shards.get(), 1);
    assert_eq!(GENESIS_CODING.extra_shards.get(), 1);

    // Another first member gives another commitment.
    let other = genesis_commitment::<AnyBlock>(digest, &pool()[1].key);
    assert_ne!(other, commitment);
}
