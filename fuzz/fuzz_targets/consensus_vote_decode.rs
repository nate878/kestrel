//! Arbitrary bytes through Commonware's Simplex vote decoder with Kestrel's scheme (consensus
//! spec V7). Must never panic, and every accepted input re-encodes to itself.
#![no_main]

use commonware_codec::{DecodeExt, Encode};
use commonware_consensus::simplex::types::Vote;
use commonware_cryptography::sha256::Digest;
use kestrel_consensus::scheme::Scheme;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(vote) = Vote::<Scheme, Digest>::decode(data.to_vec()) {
        assert_eq!(vote.encode().as_ref(), data);
    }
});
