//! Suite labels, composite signatures, addresses and key derivation. Spec: `docs/spec/crypto.md`.

pub mod address;
pub mod composite;
pub mod context;
mod error;
pub mod id;
pub mod kdf;
pub mod slh;

pub use error::Error;

#[cfg(all(feature = "test-hedged-vote", not(debug_assertions)))]
compile_error!("the test-hedged-vote feature is a test fixture and must not reach a release build");

#[cfg(test)]
mod testutil;

#[cfg(test)]
#[path = "differential_tests.rs"]
mod differential;
#[cfg(test)]
#[path = "reference_tests.rs"]
mod references;
