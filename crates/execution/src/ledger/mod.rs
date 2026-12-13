//! The ledger (execution spec): account records (A1), transfer validity, effects, fees and
//! receipts (V1, V3–V6, E, F1), and block validity (BV1).

#[cfg(test)]
mod effects_tests;
pub mod execute;
#[cfg(test)]
mod execute_tests;
#[cfg(test)]
pub(crate) mod fixtures;
pub mod records;
#[cfg(test)]
mod records_tests;
pub mod validity;
#[cfg(test)]
pub(crate) mod validity_tests;
