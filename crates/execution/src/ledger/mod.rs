//! The ledger (execution spec): account records (A) here; transfer validity and effects (V, E,
//! F) and block validity (BV) follow in M1 PR 2b and 2d.

pub mod records;
#[cfg(test)]
mod records_tests;
