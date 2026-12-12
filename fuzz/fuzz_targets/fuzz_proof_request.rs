//! Arbitrary bytes through the node's proof-request decoder (wallet-trust, Proof request and
//! reply; storage P2). Must never panic; an accepted frame re-encodes to itself, and a refused
//! one is dropped exactly when it has no `id` to answer.
#![no_main]

use kestrel_wallet::frame::{Request, RequestError, VERSION};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    match Request::decode(data) {
        Ok(request) => assert_eq!(request.encode(), data),
        Err(RequestError::Dropped) => assert!(data.len() < 5 || data[0] != VERSION),
        Err(RequestError::Invalid { id }) => {
            assert!(data.len() >= 5 && data[0] == VERSION);
            assert_eq!(id.to_be_bytes(), data[1..5]);
        }
    }
});
