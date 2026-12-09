//! Suite labels, composite signatures, addresses and key derivation. Spec: `docs/spec/crypto.md`.

pub mod address;
pub mod composite;
pub mod context;
mod error;
pub mod id;
pub mod kdf;
pub mod slh;

pub use error::Error;

#[cfg(test)]
mod testutil;

#[cfg(test)]
#[path = "differential_tests.rs"]
mod differential;
#[cfg(test)]
#[path = "reference_tests.rs"]
mod references;
