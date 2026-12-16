//! Kestrel's patches to Commonware Simplex. Spec: `docs/spec/consensus.md`.
//!
//! Patches 1 and 2 (stake weighting and the post-quantum vote scheme) live here and change no
//! upstream file. Patches 3 and 4 are patch files on the vendored crate (spec F1).

pub mod certificate;
pub mod committee;
pub mod context;
pub mod finalization;
pub mod genesis;
pub mod handshake;
pub mod key;
pub mod leader;
pub mod scheme;

#[cfg(test)]
mod tests;
