//! A finalization's bytes as Kestrel keeps them outside consensus (storage Y5's kind-1 WAL
//! entry, execution AP6): CW's `Finalization` encoding, a proposal and Patch 2's certificate.

use commonware_codec::{Copying, Decode};
use commonware_coding::ReedSolomon;
use commonware_consensus::simplex::types::Finalization;
use commonware_consensus::types::coding::{COMMITMENT_SIZE, Commitment};
use commonware_cryptography::{Digestible, Sha256, sha256::Digest};

use crate::certificate::max_certificate_size;
use crate::committee::MAX_ADMITTED;
use crate::scheme::Scheme;

/// A proposal's largest encoding: its round (epoch and view) and parent view, each a varint of
/// at most 10 bytes, then the coded commitment (CW `marshal::coding`).
pub const PROPOSAL_MAX: usize = 3 * 10 + COMMITMENT_SIZE;

/// A finalization's largest encoding: the largest proposal and a certificate of the largest
/// admitted committee (W1).
pub const FINALIZATION_MAX: usize = PROPOSAL_MAX + max_certificate_size(MAX_ADMITTED as u32);

/// Stands for the block type in CW's coded commitment, whose decoder needs only its digest
/// type. No value of it exists.
#[derive(Clone)]
pub enum AnyBlock {}

impl Digestible for AnyBlock {
    type Digest = Digest;

    fn digest(&self) -> Digest {
        match *self {}
    }
}

/// A coded commitment as CW decodes it: a finalization's payload, and the parent a block's
/// context names (execution BV1). Its checks depend only on the 32-byte digest types and the
/// embedded coding config, which every SHA-256 coding scheme shares.
pub type CodedCommitment = Commitment<AnyBlock, ReedSolomon<Sha256>, Sha256>;

/// The block a finalization names: its proposal's coded commitment's block digest (CW
/// `Commitment::block`). `None` unless `bytes` are exactly one finalization of at most
/// [`FINALIZATION_MAX`] bytes that CW's own decoder accepts, under Patch 2's certificate format.
/// Its signatures are not checked: whoever passes it on has verified it.
pub fn finalized_block(bytes: &[u8]) -> Option<Digest> {
    if bytes.len() > FINALIZATION_MAX {
        return None;
    }
    let finalization =
        Finalization::<Scheme, CodedCommitment>::decode_cfg(Copying(bytes), &MAX_ADMITTED).ok()?;
    Some(finalization.proposal.payload.block())
}

/// What a verified finalization names: its round's epoch and its block (wallet-trust E2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finalized {
    pub epoch: u64,
    pub block: Digest,
}

/// `bytes` as one finalization for `committee`'s size, within CW's `max_encode_size` for it
/// before anything is decoded (wallet-trust B1), whose certificate verifies under `committee`
/// (V5: distinct members, weight at least Q, every signature), or `None`. The wallet's E2 calls
/// it; the caller checks the epoch and the block against the header.
pub fn verify_finalization(
    bytes: &[u8],
    committee: &crate::scheme::CommitteeVerifier,
) -> Option<Finalized> {
    use commonware_cryptography::certificate::Verifier as _;
    let n = committee.certificate_codec_config();
    if bytes.len()
        > Finalization::<Scheme, CodedCommitment>::max_encode_size(u32::try_from(n).ok()?)
    {
        return None;
    }
    let finalization =
        Finalization::<Scheme, CodedCommitment>::decode_cfg(Copying(bytes), &n).ok()?;
    // Kestrel's verifier draws no randomness (V5), so a fixed generator serves CW's signature.
    let mut rng = commonware_utils::rng::TestRng::new(0);
    let strategy = commonware_parallel::Sequential;
    finalization
        .verify(&mut rng, committee, &strategy)
        .then(|| Finalized {
            epoch: finalization.proposal.round.epoch().get(),
            block: finalization.proposal.payload.block(),
        })
}
