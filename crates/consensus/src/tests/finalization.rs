//! The finalization bytes kept outside consensus: their bound and the block they name.

use commonware_codec::Encode;
use commonware_consensus::simplex::types::Finalization;
use commonware_consensus::types::coding::{COMMITMENT_DIGEST_SIZE, COMMITMENT_SIZE};

use super::*;
use crate::committee::MAX_ADMITTED;
use crate::finalization::{FINALIZATION_MAX, PROPOSAL_MAX, finalized_block, verify_finalization};

/// A finalization's bytes: CW's round, parent view and a coded commitment naming `block`, then
/// `certificate`.
fn finalization(
    round: (u64, u64),
    parent: u64,
    block: [u8; 32],
    certificate: &Certificate,
) -> Vec<u8> {
    let round = Round::new(Epoch::new(round.0), View::new(round.1));
    let mut payload = [0x5a; COMMITMENT_SIZE];
    payload[..COMMITMENT_DIGEST_SIZE].copy_from_slice(&block);
    let mut bytes = round.encode().to_vec();
    bytes.extend_from_slice(&View::new(parent).encode());
    bytes.extend_from_slice(&payload);
    bytes.extend_from_slice(&certificate.encode());
    bytes
}

/// A certificate by members 1–3 of 4, signed on a stand-in proposal.
fn signed() -> Certificate {
    let proposal = Proposal::new(
        Round::new(Epoch::new(0), View::new(1)),
        View::zero(),
        Sha256Digest::from([0; 32]),
    );
    certificate(
        4,
        &[1, 2, 3],
        &Subject::Finalize {
            proposal: &proposal,
        },
    )
}

/// A finalization names the block in its commitment's first digest; at the largest round and
/// committee it fits `FINALIZATION_MAX`.
#[test]
fn finalization_names_its_block() {
    let small = finalization((0, 5), 4, [7; 32], &signed());
    assert_eq!(finalized_block(&small), Some(Sha256Digest::from([7; 32])));

    // Every admitted member signs; the decoder reads signatures as bytes, unchecked.
    let n = MAX_ADMITTED as u32;
    let all = Certificate {
        signers: Signers::new(n, (0..n).map(Participant::new)).unwrap(),
        signatures: vec![VoteSignature([0; 2_484]); MAX_ADMITTED],
    };
    let largest = finalization((u64::MAX, u64::MAX), u64::MAX, [9; 32], &all);
    // k's varint takes 1 of the 5 bytes `max_certificate_size` allows it.
    assert_eq!(largest.len() + 4, FINALIZATION_MAX);
    assert_eq!(FINALIZATION_MAX, 315_627);
    assert_eq!(PROPOSAL_MAX, 130);
    assert_eq!(finalized_block(&largest), Some(Sha256Digest::from([9; 32])));
}

/// Bytes that are not exactly one finalization name no block.
#[test]
fn malformed_finalization_names_no_block() {
    let good = finalization((1, 9), 8, [3; 32], &signed());
    let mut trailing = good.clone();
    trailing.push(0);
    let mut padded = good.clone();
    padded.resize(FINALIZATION_MAX + 1, 0);
    // CW's coded commitment ends with its coding config, two non-zero shard counts.
    let config_at = 3 + COMMITMENT_SIZE - 4;
    let (mut no_minimum, mut no_extra) = (good.clone(), good.clone());
    no_minimum[config_at..config_at + 2].fill(0);
    no_extra[config_at + 2..config_at + 4].fill(0);
    let cases: [(&str, &[u8]); 7] = [
        ("zero minimum shards", &no_minimum),
        ("zero extra shards", &no_extra),
        ("empty", &[]),
        ("inside the proposal", &good[..90]),
        ("truncated", &good[..good.len() - 1]),
        ("trailing byte", &trailing),
        ("over the bound", &padded),
    ];
    for (what, bytes) in cases {
        assert_eq!(finalized_block(bytes), None, "{what}");
    }
}

/// B1 (wallet-trust reply check 1): a finalization over the verifying committee's own bound is
/// refused before its certificate is decoded, though it fits the global `FINALIZATION_MAX`.
#[test]
fn verify_finalization_bounds_by_committee() {
    let n = MAX_ADMITTED as u32;
    let all = Certificate {
        signers: Signers::new(n, (0..n).map(Participant::new)).unwrap(),
        signatures: vec![VoteSignature([0; 2_484]); MAX_ADMITTED],
    };
    let large = finalization((0, 5), 4, [9; 32], &all);
    assert!(large.len() <= FINALIZATION_MAX);
    let four = verifier(&[1, 1, 1, 1]);
    let (verified, allocated) = allocated_during(|| verify_finalization(&large, &four));
    assert_eq!(verified, None);
    let bound = Finalization::<Scheme, crate::finalization::CodedCommitment>::max_encode_size(4);
    assert!(
        allocated < bound,
        "allocated {allocated} bytes, the 4-member bound is {bound}"
    );

    // A well-formed four-member finalization padded past that bound is refused before any
    // decoding: nothing is allocated.
    let mut padded = finalization((0, 5), 4, [9; 32], &signed());
    padded.resize(bound + 1, 0);
    let (verified, allocated) = allocated_during(|| verify_finalization(&padded, &four));
    assert_eq!((verified, allocated), (None, 0));
}
