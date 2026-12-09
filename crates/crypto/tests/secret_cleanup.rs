//! Spec Z1: every secret key type Kestrel holds wipes itself when dropped. The wiping is done by
//! the upstream crates' `ZeroizeOnDrop` implementations; this test fails if a key type loses that
//! guarantee or a non-wiping type is swapped in. It inspects no memory, so it reads nothing
//! uninitialised and runs under Miri. Compiler copies on the stack are out of reach (Z1 limits).

use std::marker::PhantomData;

use zeroize::ZeroizeOnDrop;

/// Answers "does `T` implement `ZeroizeOnDrop`?" for a concrete type: the inherent method applies
/// when the bound holds; otherwise method lookup falls back to the trait's `false`.
struct Probe<T>(PhantomData<T>);

trait NoWipe {
    fn wipes(&self) -> bool {
        false
    }
}

impl<T> NoWipe for Probe<T> {}

impl<T: ZeroizeOnDrop> Probe<T> {
    fn wipes(&self) -> bool {
        true
    }
}

macro_rules! wipes {
    ($t:ty) => {
        Probe::<$t>(PhantomData).wipes()
    };
}

#[test]
fn composite_key_types_wipe_on_drop() {
    // CompositeSigningKey holds these two; the ML-DSA expanded key exists only while signing.
    assert!(wipes!(ml_dsa::SigningKey<ml_dsa::MlDsa44>));
    assert!(wipes!(ml_dsa::ExpandedSigningKey<ml_dsa::MlDsa44>));
    assert!(wipes!(ed25519_dalek::SigningKey));
    // Kestrel's own transient key buffers.
    assert!(wipes!(zeroize::Zeroizing<[u8; 32]>));
    assert!(wipes!(zeroize::Zeroizing<[u8; 64]>));
}

#[test]
fn slh_key_type_wipes_on_drop() {
    // SlhSigningKey holds SK.seed and SK.prf in this type.
    assert!(wipes!(slh_dsa::SigningKey<slh_dsa::Sha2_128s>));
}

/// Positive controls: the check must catch a type that leaves secrets behind.
#[test]
fn wipe_check_catches_unwiped_types() {
    // The round-1 finding: `ed25519-consensus` left the nonce prefix in memory.
    assert!(!wipes!(ed25519_consensus::SigningKey));
    // A plain copy of a seed is never wiped.
    assert!(!wipes!([u8; 32]));
}

#[test]
fn kdf_secret_types_wipe_on_drop() {
    // Phrase, its canonical copy and the PBKDF2 salt; MasterSeed and HKDF output are
    // Zeroizing<[u8; N]>, checked above. Drops run on every exit, so error paths wipe too.
    assert!(wipes!(zeroize::Zeroizing<String>));
    assert!(wipes!(bip39::Mnemonic));
}
