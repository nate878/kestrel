//! Suite labels, composite signatures, addresses and key derivation. Spec: `docs/spec/crypto.md`.

pub mod composite;
pub mod context;
mod error;
pub mod id;
pub mod kdf;
pub mod slh;

pub use error::Error;

#[cfg(test)]
mod testutil;
