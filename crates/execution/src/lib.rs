//! Ledger, staking, fees and the canonical state root over QMDB.

#[cfg(test)]
mod heap;
pub mod history;
// The protocol crate owns the receipt leaf (protocol P6); execution uses it under this path.
use kestrel_protocol::receipts;
pub mod state;
pub mod store;
