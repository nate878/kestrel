//! Arbitrary bytes through the transaction decoder (protocol P1, P2). Must never panic, and any
//! accepted input must re-encode to itself.
#![no_main]

use kestrel_protocol::tx::Transaction;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(tx) = Transaction::decode(data) else { return };
    assert_eq!(tx.encode(), data);
});
