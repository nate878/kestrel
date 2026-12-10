//! The deterministic simulation suite for Kestrel (consensus spec "Test plan", T1–T17).
//!
//! Every scenario runs Commonware's real Simplex engine (the vendored voter, batcher and
//! resolver with Patches 3 and 4) over Kestrel's `Scheme` (Patches 1 and 2), on Commonware's
//! deterministic runtime and simulated network, and is reproducible from its seed.
//!
//! The whole crate is test-only: it compiles only under `cfg(test)`, and all its dependencies
//! are dev-dependencies, so nothing here reaches a node build.
#![cfg(test)]

mod capture;
mod committee;
mod filter;
mod finality;
mod forge;
mod harness;
mod l3;
mod ledger;
mod network;
mod node;
mod observer;
mod scenarios;
