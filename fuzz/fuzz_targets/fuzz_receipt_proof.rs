//! Arbitrary bytes through the wallet's receipt-proof decoder and verifier (wallet-trust B1, H1).
//! Must never panic; any accepted input must re-encode to itself. It is verified against its own
//! header as the anchor, and, for kind 1, against an anchor that matches the proof's
//! `anchor_digest` and `mmr_leaves`, so Commonware's BMT and MMR verifiers see arbitrary input.
#![no_main]

use kestrel_execution::store::Header;
use kestrel_wallet::proof::{Anchor, ReceiptProof};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(proof) = ReceiptProof::decode(data) else { return };
    assert_eq!(proof.encode().as_deref(), Ok(data));
    let Ok(header) = Header::decode(&proof.header) else {
        unreachable!("the decoder accepted a header Header::decode refuses")
    };
    let _ = proof.verify(&header, header.height, proof.index);
    if let Anchor::History {
        anchor_digest,
        mmr_leaves,
        digests,
    } = &proof.anchor
    {
        let anchor = Header {
            height: *mmr_leaves,
            digest: *anchor_digest,
            history_root: digests.first().copied().unwrap_or(header.history_root),
            ..header
        };
        let _ = proof.verify(&anchor, header.height, proof.index);
    }
});
