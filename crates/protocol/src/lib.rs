//! Transaction, block, certificate and handoff formats and their canonical encodings
//! (protocol spec). It is the only copy of the HeaderV1 reader, the receipt leaf and state
//! scheme 1 (P6).

pub mod header;
mod reader;
pub mod receipts;
pub mod state;
pub mod tx;
#[cfg(test)]
mod tx_tests;
