//! Signing rules on top of Commonware's vote journal, and key rotation. Spec: `docs/spec/signer.md`.
//!
//! The signer record ([`Record`]) holds the consensus key and its binding. It is retired
//! durably (K5). Keys are provisioned inside the record (K7, K8); rotation (K6) is M3's.

mod error;
mod provision;
mod record;
mod retire;
mod start;
mod vote;

pub use error::Error;
pub use provision::Provisioned;
pub use record::{Binding, PARTITION, Record};
pub use start::{Reason, Startup, journal_partition};
