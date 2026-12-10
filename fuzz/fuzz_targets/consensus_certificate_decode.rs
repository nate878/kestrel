//! Arbitrary bytes through the certificate decoder for a committee of n (consensus spec V7).
//! Must never panic or allocate past n signatures, and every accepted input re-encodes to itself.
#![no_main]

use commonware_codec::{Decode, Encode};
use kestrel_consensus::certificate::Certificate;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let [n, rest @ ..] = data else { return };
    // Committee sizes 1 ..= 128 (wallet-trust E3).
    let n = usize::from(*n % 128) + 1;
    if let Ok(c) = Certificate::decode_cfg(rest.to_vec(), &n) {
        assert!(c.signers.len() <= n && c.signatures.len() == c.signers.count());
        assert_eq!(c.encode().as_ref(), rest);
    }
});
