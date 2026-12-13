//! Genesis's fixed consensus context and coding commitment (protocol spec, Block: Genesis).
//! Genesis carries no context bytes, so every node derives both from the genesis digest and the
//! committee's first member, the lowest key, since W1 admits only ascending keys. Commonware
//! never certifies genesis: marshal starts from this commitment.

use commonware_coding::{Config as CodingConfig, ReedSolomon};
use commonware_consensus::marshal::coding::types::hash_context;
use commonware_consensus::simplex::types::Context;
use commonware_consensus::types::coding::Commitment;
use commonware_consensus::types::{Round, View};
use commonware_cryptography::sha256::Digest;
use commonware_cryptography::{Digestible, Sha256};
use commonware_utils::NZU16;

use crate::key::ValidatorKey;

/// Genesis is not coded: one data shard and one extra, as CW's coding harness uses.
pub const GENESIS_CODING: CodingConfig = CodingConfig {
    minimum_shards: NZU16!(1),
    extra_shards: NZU16!(1),
};

/// A coded commitment over blocks of type `B`; its bytes do not depend on `B`.
pub type Coded<B> = Commitment<B, ReedSolomon<Sha256>, Sha256>;

/// Genesis's context: round (0, 0), `first_member` as leader, and as parent view 0 with three
/// zero digests and [`GENESIS_CODING`].
pub fn genesis_context<B: Digestible<Digest = Digest>>(
    first_member: &ValidatorKey,
) -> Context<Coded<B>, ValidatorKey> {
    let zero = Digest::from([0; 32]);
    Context {
        round: Round::zero(),
        leader: first_member.clone(),
        parent: (
            View::zero(),
            Coded::<B>::from((zero, zero, zero, GENESIS_CODING)),
        ),
    }
}

/// Genesis's coding commitment: `genesis_digest` twice, the hash of [`genesis_context`], and
/// [`GENESIS_CODING`].
pub fn genesis_commitment<B: Digestible<Digest = Digest>>(
    genesis_digest: Digest,
    first_member: &ValidatorKey,
) -> Coded<B> {
    let context = hash_context::<Sha256, _>(&genesis_context::<B>(first_member));
    Coded::<B>::from((genesis_digest, genesis_digest, context, GENESIS_CODING))
}
