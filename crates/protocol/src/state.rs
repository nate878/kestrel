//! State scheme 1's header commitment (wallet-trust, State proof; decision 0014).

use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};

/// Scheme 1's domain tag and number.
const STATE_TAG: &[u8] = b"KESTREL-STATE";
pub const SCHEME_1: u16 = 0x0001;

/// `scheme1(r) = H("KESTREL-STATE", 0x0001 ‖ r)`, the header's `state_root` for canonical root r.
pub fn scheme1(root: &Digest) -> Digest {
    Sha256::hash(&[STATE_TAG, &SCHEME_1.to_be_bytes(), &root.0])
}
