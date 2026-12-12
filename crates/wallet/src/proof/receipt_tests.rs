//! Wallet-trust H1 and B1 for receipt proofs: kind 0 only for the anchor itself, kind 1 only
//! through the anchor's history at its height, and decoding exact and bounded.

use super::fixtures::*;
use super::receipt::{BMT_MAX_SIBLINGS, MMR_MAX_DIGESTS, RECEIPT_PROOF_MAX};
use super::{Anchor, Error, ReceiptProof};
use commonware_cryptography::{Sha256, sha256::Digest};
use commonware_runtime::Supervisor as _;
use kestrel_execution::{
    receipts,
    store::{HEADER_MAX, HEADER_PREFIX, Header},
};

fn round_trip(proof: &ReceiptProof) -> ReceiptProof {
    let back = ReceiptProof::decode(&proof.encode().unwrap()).unwrap();
    assert_eq!(&back, proof);
    back
}

/// Kind 0: the receipt verifies in the anchor's own block, at every index.
#[test]
fn kind0_round_trips_and_verifies() {
    for index in 0..5 {
        let (proof, anchor) = kind0(9, index);
        let v = round_trip(&proof).verify(&anchor, 9, index).unwrap();
        assert_eq!(
            (v.receipt, v.index, v.height),
            (block_receipts(9)[index as usize], index, 9)
        );
        assert_eq!(v.block, anchor.digest);
    }
}

/// Kind 1: an old receipt verifies through the anchor's history root, at the anchor's size.
#[test]
fn kind1_round_trips_and_verifies() {
    run(|ctx| async move {
        for (height, index) in [(0, 0), (6, 1), (12, 2)] {
            let (proof, anchor) =
                kind1(ctx.child("k"), &format!("rt{height}"), height, index, 13).await;
            let v = round_trip(&proof).verify(&anchor, height, index).unwrap();
            assert_eq!((v.index, v.height), (index, height));
        }
    });
}

/// A valid proof for another receipt of the requested block is refused: the wallet asked for
/// one index (wallet-trust, Proof request and reply).
#[test]
fn receipt_proof_for_other_index_rejected() {
    let (proof, anchor) = kind0(9, 1);
    assert!(proof.verify(&anchor, 9, 1).is_ok());
    for asked in [0, 2, u32::MAX] {
        assert_eq!(
            proof.verify(&anchor, 9, asked),
            Err(Error::Block),
            "asked {asked}"
        );
    }
    run(|ctx| async move {
        let (proof, anchor) = kind1(ctx.child("k"), "idx", 6, 1, 13).await;
        assert!(proof.verify(&anchor, 6, 1).is_ok());
        assert_eq!(proof.verify(&anchor, 6, 0), Err(Error::Block));
    });
}

/// H1's refusals for kind 0: another anchor, a changed receipt, index or leaf count.
#[test]
fn kind0_refusals() {
    let (proof, anchor) = kind0(9, 1);
    let (_, other) = kind0(8, 0);
    assert_eq!(proof.verify(&other, 9, proof.index), Err(Error::Anchor));
    let mut p = proof.clone();
    p.receipt[0] ^= 1;
    assert_eq!(p.verify(&anchor, 9, p.index), Err(Error::Proof));
    let mut p = proof.clone();
    p.index = 2;
    assert_eq!(p.verify(&anchor, 9, p.index), Err(Error::Proof));
    let mut p = proof.clone();
    p.branch.leaf_count += 1;
    assert_eq!(p.verify(&anchor, 9, p.index), Err(Error::Proof));
    // A receipt of another block, proved in its own tree, is refused against this header.
    let (foreign, _) = kind0(8, 0);
    let mut p = proof.clone();
    p.receipt = foreign.receipt;
    p.branch = foreign.branch;
    assert_eq!(p.verify(&anchor, 9, p.index), Err(Error::Proof));
}

/// H1's refusals for kind 1: another anchor digest, `mmr_leaves` other than the anchor's height,
/// a header at or above the anchor, a changed digest, and another history root.
#[test]
fn kind1_refusals() {
    run(|ctx| async move {
        let (proof, anchor) = kind1(ctx.child("k"), "refusals", 6, 1, 13).await;
        let Anchor::History { digests, .. } = &proof.anchor else {
            unreachable!()
        };
        let with = |f: &dyn Fn(&mut Digest, &mut u64, &mut Vec<Digest>)| {
            let mut p = proof.clone();
            if let Anchor::History {
                anchor_digest,
                mmr_leaves,
                digests,
            } = &mut p.anchor
            {
                f(anchor_digest, mmr_leaves, digests);
            }
            p.verify(&anchor, 6, p.index)
        };
        assert_eq!(
            with(&|a, _, _| *a = Digest::from(h("x", 0))),
            Err(Error::Anchor)
        );
        assert_eq!(with(&|_, l, _| *l -= 1), Err(Error::Anchor));
        assert_eq!(with(&|_, l, _| *l += 1), Err(Error::Anchor));
        assert_eq!(
            with(&|_, _, d| d[0] = Digest::from(h("x", 1))),
            Err(Error::Proof)
        );
        assert_eq!(
            with(&|_, _, d| d.truncate(digests.len() - 1)),
            Err(Error::Proof)
        );

        let mut moved = anchor;
        moved.history_root = Digest::from(h("x", 2));
        assert_eq!(proof.verify(&moved, 6, proof.index), Err(Error::Proof));

        // A header at the anchor's own height is refused as not covered, before CW's verifier,
        // even with `mmr_leaves` and the digest matching that anchor.
        let mut high = anchor;
        high.height = 6;
        let mut p = proof.clone();
        if let Anchor::History {
            anchor_digest,
            mmr_leaves,
            ..
        } = &mut p.anchor
        {
            *anchor_digest = high.digest;
            *mmr_leaves = 6;
        }
        assert_eq!(p.verify(&high, 6, p.index), Err(Error::Anchor));

        // Kind 0 is refused for a header that is not the anchor, even if it is in history.
        let mut p = proof.clone();
        p.anchor = Anchor::Itself;
        assert_eq!(p.verify(&anchor, 6, p.index), Err(Error::Anchor));
    });
}

/// Decoding is exact: format, anchor kind, header and trailing bytes.
#[test]
fn receipt_proof_decode_is_exact() {
    let (proof, _) = kind0(9, 1);
    let good = proof.encode().unwrap();
    let mut b = good.clone();
    b[0] = 2;
    assert_eq!(ReceiptProof::decode(&b), Err(Error::Malformed("format")));
    let mut b = good.clone();
    *b.last_mut().unwrap() = 2;
    assert_eq!(
        ReceiptProof::decode(&b),
        Err(Error::Malformed("anchor_kind"))
    );
    let mut b = good.clone();
    b.push(0);
    assert_eq!(
        ReceiptProof::decode(&b),
        Err(Error::Malformed("trailing bytes"))
    );
    assert_eq!(
        ReceiptProof::decode(&good[..good.len() - 1]),
        Err(Error::Malformed("anchor_kind"))
    );
    // A header shorter than the HeaderV1 prefix, or of another version, is malformed.
    let mut p = proof.clone();
    p.header.truncate(HEADER_PREFIX - 1);
    assert_eq!(
        ReceiptProof::decode(&p.encode().unwrap()),
        Err(Error::Malformed("header_len"))
    );
    let mut p = proof.clone();
    p.header[0] = 2;
    assert_eq!(
        ReceiptProof::decode(&p.encode().unwrap()),
        Err(Error::Malformed("header"))
    );
}

/// B1 (`oversized_inputs_rejected_early`): the whole proof, the BMT and MMR branch counts and the
/// header length are refused at their bounds before anything after them is read.
#[test]
fn oversized_inputs_rejected_early() {
    assert_eq!(
        ReceiptProof::decode(&vec![0xff; RECEIPT_PROOF_MAX + 1]),
        Err(Error::TooLarge {
            what: "receipt proof",
            len: RECEIPT_PROOF_MAX + 1,
            max: RECEIPT_PROOF_MAX
        })
    );
    let (proof, _) = kind0(9, 1);
    let good = proof.encode().unwrap();
    // n is the byte after format, receipt, index and leaf count.
    let n_at = 1 + 132 + 4 + 4;
    let mut b = good.clone();
    b[n_at] = (BMT_MAX_SIBLINGS + 1) as u8;
    assert!(matches!(
        ReceiptProof::decode(&b),
        Err(Error::TooLarge { what: "branch", .. })
    ));
    let len_at = n_at + 1 + 32 * proof.branch.siblings.len();
    let mut b = good[..len_at].to_vec();
    b.extend_from_slice(&((HEADER_MAX + 1) as u16).to_be_bytes());
    assert!(matches!(
        ReceiptProof::decode(&b),
        Err(Error::TooLarge { what: "header", .. })
    ));
    let mut p = proof.clone();
    p.branch.siblings = vec![Digest::from([1; 32]); BMT_MAX_SIBLINGS + 1];
    assert!(matches!(p.encode(), Err(Error::TooLarge { .. })));
    let mut p = proof.clone();
    p.anchor = Anchor::History {
        anchor_digest: Digest::from([0; 32]),
        mmr_leaves: 1,
        digests: vec![Digest::from([1; 32]); MMR_MAX_DIGESTS + 1],
    };
    assert!(matches!(p.encode(), Err(Error::TooLarge { .. })));
    // m is read before any MMR digest.
    let mut b = good[..good.len() - 1].to_vec();
    b.push(1);
    b.extend_from_slice(&[0; 32]);
    b.extend_from_slice(&1u64.to_be_bytes());
    b.push((MMR_MAX_DIGESTS + 1) as u8);
    assert!(matches!(
        ReceiptProof::decode(&b),
        Err(Error::TooLarge { what: "branch", .. })
    ));
}

/// The largest proof B1 allows (32 siblings, a 1,024-byte header, 122 MMR digests) fits in
/// 8,192 bytes and round-trips.
#[test]
fn largest_receipt_proof_round_trips() {
    let (mut proof, _) = kind0(9, 1);
    proof.branch.siblings = vec![Digest::from([1; 32]); BMT_MAX_SIBLINGS];
    proof.header.resize(HEADER_MAX, 0);
    proof.anchor = Anchor::History {
        anchor_digest: Digest::from([2; 32]),
        mmr_leaves: u64::MAX,
        digests: vec![Digest::from([3; 32]); MMR_MAX_DIGESTS],
    };
    let bytes = proof.encode().unwrap();
    assert!(bytes.len() <= RECEIPT_PROOF_MAX);
    assert_eq!(ReceiptProof::decode(&bytes).unwrap(), proof);
    // An anchor at the largest height, with `mmr_leaves` to match: CW's verifier refuses the
    // branch instead of panicking on the location.
    let anchor_bytes = header(
        u64::MAX,
        &Digest::from([4; 32]),
        &Digest::from([5; 32]),
        HEADER_PREFIX,
    );
    let anchor = Header::decode(&anchor_bytes).unwrap();
    proof.anchor = Anchor::History {
        anchor_digest: anchor.digest,
        mmr_leaves: u64::MAX,
        digests: vec![Digest::from([3; 32]); MMR_MAX_DIGESTS],
    };
    assert_eq!(proof.verify(&anchor, 9, proof.index), Err(Error::Proof));
}

/// The verifier answers a request (Codex round 1 on PR 3a): a valid proof for any other block
/// than the one asked for is refused, whatever the anchor covers.
#[test]
fn proof_for_another_block_refused() {
    let (proof, anchor) = kind0(9, 1);
    assert_eq!(proof.verify(&anchor, 8, proof.index), Err(Error::Block));
    run(|ctx| async move {
        let (proof, anchor) = kind1(ctx.child("k"), "another", 6, 1, 13).await;
        assert!(proof.verify(&anchor, 6, proof.index).is_ok());
        for asked in [0, 5, 7, 12, 13] {
            assert_eq!(
                proof.verify(&anchor, asked, proof.index),
                Err(Error::Block),
                "asked {asked}"
            );
        }
    });
}

/// A receipt is version 0x01 (wallet-trust, Receipt): another version is refused when decoding
/// and encoding, even with a valid inclusion branch.
#[test]
fn receipt_version_checked() {
    let mut rs = block_receipts(9);
    rs[1][0] = 0x02;
    let root = receipts::root(&rs);
    let branch = receipts::proof(&rs, 1).unwrap();
    assert!(
        branch
            .verify_element_inclusion::<Sha256>(1, &receipts::leaf(&rs[1]), &root)
            .is_ok()
    );
    let mut proof = ReceiptProof {
        receipt: rs[1],
        index: 1,
        branch,
        header: header(9, &root, &Digest::from(h("history", 9)), HEADER_PREFIX),
        anchor: Anchor::Itself,
    };
    assert_eq!(proof.encode(), Err(Error::Malformed("receipt version")));
    // The same bytes with the version patched after encoding.
    proof.receipt[0] = 0x01;
    let mut bytes = proof.encode().unwrap();
    bytes[1] = 0x02;
    assert_eq!(
        ReceiptProof::decode(&bytes),
        Err(Error::Malformed("receipt version"))
    );
}

/// The header's minimum length is checked before its bytes are taken (Codex round 1 on PR 3a).
#[test]
fn short_header_len_refused_before_reading() {
    let (proof, _) = kind0(9, 1);
    let good = proof.encode().unwrap();
    let len_at = 1 + 132 + 4 + 4 + 1 + 32 * proof.branch.siblings.len();
    let mut b = good[..len_at].to_vec();
    b.extend_from_slice(&((HEADER_PREFIX - 1) as u16).to_be_bytes());
    assert_eq!(
        ReceiptProof::decode(&b),
        Err(Error::Malformed("header_len"))
    );
}
