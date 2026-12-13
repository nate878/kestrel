//! The ledger (execution spec): account records (A1), and transfer validity, effects, fees and
//! receipts (V1, V3–V6, E, F1). V2 and block validity (BV) follow in M1 PR 2d.

#[cfg(test)]
mod effects_tests;
pub mod execute;
#[cfg(test)]
mod execute_tests;
#[cfg(test)]
mod fixtures;
pub mod records;
#[cfg(test)]
mod records_tests;
