//! State sync over the network (storage Y1–Y6, network C3; decision 0053): one Commonware p2p
//! resolver on the sync channel.

pub mod key;
#[cfg(test)]
mod key_tests;
pub mod serve;
#[cfg(test)]
mod serve_tests;
