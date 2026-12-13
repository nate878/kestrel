//! The genesis state and header (execution spec, Genesis state; protocol spec, Genesis) and
//! W1 at genesis.

use crate::{
    genesis::GenesisError,
    ledger::records::{self, BalanceLeaf, key_record_key, leaf_key},
    receipts,
    state::scheme1,
    store::{Error, testing::*},
};
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use commonware_runtime::Supervisor as _;
use kestrel_consensus::committee::CommitteeError;
use kestrel_crypto::{
    address::{Address, fingerprint},
    composite::{CompositePurpose, CompositeSigningKey},
    slh::{SlhPurpose, SlhSigningKey},
};
use kestrel_protocol::{
    block::tx_root,
    genesis::{EPOCH_LENGTH_M1, Genesis, GenesisAccount, chain_id, committee_hash},
    header::HeaderM1,
    tx::Keys,
};

/// The history root over zero leaves (`vectors/history-root.json`).
const EMPTY_HISTORY: &str = "01d448afd928065458cf670b60f5a594d735af0172c8d67f22a81680132681ca";

fn addr(label: &str, i: u8) -> Address {
    Address::from_hash(Sha256::hash(&[label.as_bytes(), &[i]]).0)
}

/// `n` validator keys, ascending, weight 100 each, with `suite` for every member.
fn record(n: u8, suite: u16) -> Vec<u8> {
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
fn genesis(members: u8, suite: u16) -> Genesis {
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

/// Every account's leaf has nonce 0 and its balance, keys where given, and a payout absent
/// from the accounts has a leaf with balance 0; a payout that is an account keeps its leaf.
#[test]
fn genesis_state() {
    run(|ctx| async move {
        let g = genesis(4, 1);
        let store = TestStore::create(ctx.child("create"), &layout("node"), &g)
            .await
            .unwrap();
        let state = store.state();
        for a in &g.accounts {
            let leaf = state.get(&leaf_key(&a.address)).await.unwrap();
            let keys = state.get(&key_record_key(&a.address)).await.unwrap();
            let read = records::account(&a.address, leaf.as_deref(), keys.as_deref())
                .unwrap()
                .unwrap();
            assert_eq!(read.leaf.balance, a.balance);
            assert_eq!(read.leaf.nonce, 0);
            assert_eq!(
                read.keys.map(|k| k.public_key),
                a.keys.as_ref().map(|k| k.public_key)
            );
        }
        let zero = BalanceLeaf {
            balance: 0,
            nonce: 0,
            has_keys: false,
        };
        for p in &g.payouts[1..] {
            let leaf = state.get(&leaf_key(p)).await.unwrap().unwrap();
            assert_eq!(BalanceLeaf::decode(&leaf), Ok(zero));
        }
        let first = state.get(&leaf_key(&g.payouts[0])).await.unwrap().unwrap();
        assert_eq!(
            BalanceLeaf::decode(&first).unwrap().balance,
            g.accounts[0].balance
        );
    });
}

/// The genesis header's every field (protocol spec, Genesis), and its digest is the tip's.
#[test]
fn genesis_header_fields() {
    run(|ctx| async move {
        let g = genesis(4, 1);
        let store = TestStore::create(ctx.child("create"), &layout("node"), &g)
            .await
            .unwrap();
        let retained = store.retained(0).await.unwrap().unwrap();
        let header = HeaderM1::decode(&retained.header).unwrap();
        let zero = Digest::from([0; 32]);
        let mut empty = [0u8; 32];
        for (i, b) in empty.iter_mut().enumerate() {
            *b = u8::from_str_radix(&EMPTY_HISTORY[2 * i..2 * i + 2], 16).unwrap();
        }
        let expected = HeaderM1 {
            chain_id: chain_id(&g.encode()),
            height: 0,
            epoch: 0,
            timestamp_ms: g.time_ms,
            parent: zero,
            tx_root: tx_root(&[]),
            receipts_root: receipts::root(&[]),
            state_root: scheme1(&store.state().root()),
            history_root: Digest::from(empty),
            next_committee: committee_hash(&g.committee_record),
            context_digest: zero,
        };
        assert_eq!(header, expected);
        assert_eq!(store.published().tip().header.digest, header.digest());
        assert!(retained.receipts.is_empty());
    });
}

/// A genesis whose committee W1 refuses, or whose member has another suite, is refused, and
/// nothing is created.
#[test]
fn genesis_committee_must_pass_w1() {
    run(|ctx| async move {
        let five = TestStore::create(ctx.child("five"), &layout("five"), &genesis(5, 1)).await;
        assert!(matches!(
            five,
            Err(Error::Genesis(GenesisError::Committee(
                CommitteeError::NotThreeFPlusOne { n: 5 }
            )))
        ));
        let suite = TestStore::create(ctx.child("suite"), &layout("suite"), &genesis(4, 2)).await;
        assert!(matches!(
            suite,
            Err(Error::Genesis(GenesisError::MemberSuite {
                index: 0,
                suite: 2
            }))
        ));
        TestStore::create(ctx.child("again"), &layout("five"), &genesis(4, 1))
            .await
            .unwrap();
    });
}
