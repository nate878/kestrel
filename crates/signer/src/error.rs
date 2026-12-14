//! Errors. Every one of them stops the node: the signer record is never guessed at.

use core::fmt;

#[derive(Debug)]
pub enum Error {
    /// `open` found no record: no partition, a missing copy, or a record holding neither KEY
    /// nor BINDING. A voter's lost or damaged record never looks like a fresh start (network
    /// D2; decision 0040).
    Missing,
    /// `create` found a `signer` partition that already holds a blob (network D2).
    Exists,
    /// The record holds a value the signer spec does not allow.
    Corrupt { what: &'static str, detail: String },
    /// A `Metadata` operation failed, including CW's corruption of both copies.
    Metadata {
        op: &'static str,
        source: commonware_storage::metadata::Error,
    },
    /// A storage operation outside `Metadata` failed.
    Storage {
        op: &'static str,
        source: commonware_runtime::Error,
    },
    /// The stored key does not form a composite key.
    Key(kestrel_crypto::Error),
    /// The runtime's generator failed while drawing a new key.
    Rng(String),
    /// A new key could not be formed from the drawn bytes.
    Generate(kestrel_crypto::Error),
    /// A write failed earlier, which drops CW's handle; the record must be reopened.
    Closed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("the signer record is missing"),
            Self::Exists => f.write_str("a signer record already exists"),
            Self::Corrupt { what, detail } => {
                write!(f, "the signer record is corrupt: {what}: {detail}")
            }
            Self::Metadata { op, source } => write!(f, "signer record: {op}: {source}"),
            Self::Storage { op, source } => write!(f, "signer record: {op}: {source}"),
            Self::Key(e) => write!(f, "signer record: the stored key is invalid: {e:?}"),
            Self::Rng(cause) => write!(f, "signer record: the generator failed: {cause}"),
            Self::Generate(e) => write!(f, "signer record: generating a new key failed: {e:?}"),
            Self::Closed => f.write_str("signer record: used after a failed write"),
        }
    }
}

impl std::error::Error for Error {}
