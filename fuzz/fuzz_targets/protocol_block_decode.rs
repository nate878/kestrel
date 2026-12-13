//! Arbitrary bytes through the block decoder (protocol P1, P2). Must never panic, and any
//! accepted input must re-encode to itself.
#![no_main]

use kestrel_protocol::block::Block;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(block) = Block::decode(data) else { return };
    assert_eq!(block.encode().as_deref(), Ok(data));
});
