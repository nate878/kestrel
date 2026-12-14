//! The coded runs' chain: a real genesis whose committee is the run's validators and whose
//! accounts are the load's (`load.rs`), with the testing chain's fees (decision 0041, D-5).

use commonware_cryptography::{Hasher as _, Sha256};
use kestrel_crypto::address::Address;
use kestrel_crypto::context::Suite;
use kestrel_protocol::genesis::{EPOCH_LENGTH_M1, Genesis};

use crate::committee::Validators;
use crate::load::Wallets;

/// The genesis committee record: `validators`' keys, ascending, at their weights.
fn record(validators: &Validators) -> Vec<u8> {
    let n = u16::try_from(validators.n()).expect("a small committee");
    let mut out = vec![1];
    out.extend_from_slice(&0u64.to_be_bytes());
    out.extend_from_slice(&1u64.to_be_bytes());
    out.extend_from_slice(&n.to_be_bytes());
    for (key, weight) in validators.keys.iter().zip(&validators.weights) {
        out.extend_from_slice(&Suite::Composite.id().to_be_bytes());
        out.extend_from_slice(key.composite().as_bytes());
        out.extend_from_slice(&weight.to_be_bytes());
    }
    out
}

/// The run's genesis at `time_ms`: `validators`, each with its own payout, and `wallets` funded.
pub fn genesis(validators: &Validators, wallets: &Wallets, time_ms: u64) -> Genesis {
    let payouts = (0..validators.n())
        .map(|i| Address::from_hash(Sha256::hash(&[b"payout", &(i as u64).to_be_bytes()]).0))
        .collect();
    let mut accounts = wallets.genesis();
    accounts.sort_by(|a, b| a.address.hash().cmp(b.address.hash()));
    Genesis {
        time_ms,
        epoch_length: EPOCH_LENGTH_M1,
        fee_per_byte: 1_000,
        sig_fee: 100_000,
        creation_fee: 30_000_000,
        committee_record: record(validators),
        payouts,
        accounts,
    }
}
