//! Arbitrary bytes through the wallet's proof-reply decoder, for both request kinds
//! (wallet-trust, Proof request and reply; B1). Must never panic; an accepted frame is within
//! the cap and re-encodes to itself.
#![no_main]

use kestrel_wallet::frame::{Kind, REPLY_MAX, Reply};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    for kind in [Kind::State, Kind::Receipt] {
        if let Ok(reply) = Reply::decode(data, kind) {
            assert!(data.len() <= REPLY_MAX);
            assert_eq!(reply.encode(kind).as_deref(), Ok(data));
        }
    }
});
