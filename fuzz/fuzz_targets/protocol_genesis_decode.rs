//! Arbitrary bytes through the genesis body decoder (protocol P5, P2). Must never panic, and any
//! accepted input must re-encode to itself.
#![no_main]

use kestrel_protocol::genesis::Genesis;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(genesis) = Genesis::decode(data) else { return };
    assert_eq!(genesis.encode(), data);
});
