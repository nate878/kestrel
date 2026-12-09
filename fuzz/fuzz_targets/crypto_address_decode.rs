//! Arbitrary strings through the address decoder (crypto spec A3). Must never panic, and any
//! accepted string must be the canonical encoding of what it decodes to.
#![no_main]

use kestrel_crypto::address::Address;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(s) = std::str::from_utf8(data) else { return };
    if let Ok(a) = Address::decode(s) {
        assert_eq!(a.encode(), s);
    }
});
