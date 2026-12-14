//! A real chain's fixtures, for the store's tests and, with `test-utils`, other crates': a
//! genesis with `n` members, a block's consensus context, and the pinned leader of a view.
//! Moved unchanged from `genesis_tests` and `ledger::validity_tests` (M1 PR 6a).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::genesis;
use commonware_codec::Encode as _;
use commonware_coding::Config as CodingConfig;
use commonware_consensus::simplex::types::Context;
use commonware_consensus::types::{Epoch, Round, View};
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use commonware_utils::NZU16;
use kestrel_consensus::{finalization::CodedCommitment, key::ValidatorKey, leader::Schedule};
use kestrel_crypto::{
    address::{Address, fingerprint},
    composite::{CompositePurpose, CompositeSigningKey},
    slh::{SlhPurpose, SlhSigningKey},
};
use kestrel_protocol::{
    genesis::{EPOCH_LENGTH_M1, Genesis, GenesisAccount},
    tx::Keys,
};

fn d(b: u8) -> Digest {
    Digest::from([b; 32])
}

/// An address from a label and an index.
pub fn addr(label: &str, i: u8) -> Address {
    Address::from_hash(Sha256::hash(&[label.as_bytes(), &[i]]).0)
}

/// `n` validator keys, ascending, weight 100 each, with `suite` for every member.
pub fn record(n: u8, suite: u16) -> Vec<u8> {
    let mut keys: Vec<[u8; 1_344]> = (0..n)
        .map(|i| {
            let key =
                CompositeSigningKey::from_bytes(&[i + 1; 64], CompositePurpose::ValidatorConsensus);
            *key.unwrap().public_key().as_bytes()
        })
        .collect();
    keys.sort();
    let mut out = vec![1];
    out.extend_from_slice(&0u64.to_be_bytes());
    out.extend_from_slice(&1u64.to_be_bytes());
    out.extend_from_slice(&u16::from(n).to_be_bytes());
    for key in keys {
        out.extend_from_slice(&suite.to_be_bytes());
        out.extend_from_slice(&key);
        out.extend_from_slice(&100u64.to_be_bytes());
    }
    out
}

/// Four members; three plain accounts and one with keys; the first payout is an account's,
/// the rest are not.
pub fn genesis(members: u8, suite: u16) -> Genesis {
    let spending =
        CompositeSigningKey::from_bytes(&[7; 64], CompositePurpose::AccountSpending).unwrap();
    let recovery = SlhSigningKey::from_seed(&[9; 48], SlhPurpose::AccountRecovery).public_key();
    let mut accounts: Vec<GenesisAccount> = (0..3)
        .map(|i| GenesisAccount {
            address: addr("account", i),
            balance: 1_000 + u64::from(i),
            keys: None,
        })
        .collect();
    accounts.push(GenesisAccount {
        address: Address::wallet_account(&spending.public_key(), &recovery),
        balance: 9_000,
        keys: Some(Keys {
            public_key: *spending.public_key().as_bytes(),
            recovery: fingerprint(&recovery),
        }),
    });
    accounts.sort_by(|a, b| a.address.hash().cmp(b.address.hash()));
    let mut payouts: Vec<Address> = (1..members).map(|i| addr("payout", i)).collect();
    payouts.insert(0, accounts[0].address);
    Genesis {
        time_ms: 1_765_000_000_000,
        epoch_length: EPOCH_LENGTH_M1,
        fee_per_byte: 1_000,
        sig_fee: 100_000,
        creation_fee: 30_000_000,
        committee_record: record(members, suite),
        payouts,
        accounts,
    }
}

/// The context bytes of a block at `view` on `parent`, led by `leader`.
pub fn context(view: u64, leader: &ValidatorKey, parent: &Digest) -> Vec<u8> {
    let config = CodingConfig {
        minimum_shards: NZU16!(1),
        extra_shards: NZU16!(1),
    };
    Context {
        round: Round::new(Epoch::zero(), View::new(view)),
        leader: leader.clone(),
        parent: (
            View::new(view - 1),
            CodedCommitment::from((*parent, d(0xa1), d(0xa2), config)),
        ),
    }
    .encode()
    .to_vec()
}

/// The pinned leader of `view` in epoch 0.
pub fn leader(genesis: &Genesis, view: u64) -> ValidatorKey {
    let committee = genesis::admit(genesis).unwrap();
    let schedule = Schedule::new(committee.committee());
    schedule
        .leader(Round::new(Epoch::zero(), View::new(view)))
        .unwrap()
        .clone()
}
