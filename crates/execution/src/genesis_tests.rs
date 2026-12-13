//! The genesis state and header (execution spec, Genesis state; protocol spec, Genesis) and
//! W1 at genesis.

use crate::{
    genesis::{self, GenesisError},
    ledger::records::{self, BalanceLeaf, key_record_key, leaf_key},
    state::{Key, Record, scheme1},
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
    genesis::{
        self as body, ACCOUNTS_MAX, COMMITTEE_MAX, EPOCH_LENGTH_M1, Genesis, GenesisAccount,
        chain_id, committee_hash,
    },
    header::HeaderM1,
    tx::Keys,
};
use std::collections::BTreeSet;

/// The history root over zero leaves (`vectors/history-root.json`).
const EMPTY_HISTORY: &str = "01d448afd928065458cf670b60f5a594d735af0172c8d67f22a81680132681ca";
/// The BMT root over zero leaves (kestrel-protocol `vectors/receipts-root.json`).
const EMPTY_BMT: &str = "d4f280154cb1f1ecee668774e73759cdff911f869b36bb77a89b2e1d91166e63";

fn digest(hex: &str) -> Digest {
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap();
    }
    Digest::from(out)
}

fn addr(label: &str, i: u8) -> Address {
    Address::from_hash(Sha256::hash(&[label.as_bytes(), &[i]]).0)
}

/// `n` validator keys, ascending, weight 100 each, with `suite` for every member.
pub(crate) fn record(n: u8, suite: u16) -> Vec<u8> {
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
pub(crate) fn genesis(members: u8, suite: u16) -> Genesis {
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
        let store = TestStore::create(ctx.child("create"), &layout("node"), &g.encode())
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
        let store = TestStore::create(ctx.child("create"), &layout("node"), &g.encode())
            .await
            .unwrap();
        let retained = store.retained(0).await.unwrap().unwrap();
        let header = HeaderM1::decode(&retained.header).unwrap();
        let zero = Digest::from([0; 32]);
        let expected = HeaderM1 {
            chain_id: chain_id(&g.encode()),
            height: 0,
            epoch: 0,
            timestamp_ms: g.time_ms,
            parent: zero,
            tx_root: digest(EMPTY_BMT),
            receipts_root: digest(EMPTY_BMT),
            state_root: scheme1(&store.state().root()),
            history_root: digest(EMPTY_HISTORY),
            next_committee: committee_hash(&g.committee_record),
            context_digest: zero,
        };
        assert_eq!(header, expected);
        assert_eq!(store.published().tip().header.digest, header.digest());
        assert!(retained.receipts.is_empty());
    });
}

/// A genesis whose body does not decode, whose committee W1 refuses, or whose member has
/// another suite or a key that does not decode, is refused before any storage is touched:
/// Commonware's auditor sees no event.
#[test]
fn genesis_committee_must_pass_w1() {
    run(|ctx| async move {
        let mut bad_key = genesis(4, 1);
        // Member 0's Ed25519 half becomes the identity point, which never decodes.
        let ed = 19 + 2 + 1_312;
        bad_key.committee_record[ed..ed + 32].copy_from_slice(&{
            let mut identity = [0u8; 32];
            identity[0] = 1;
            identity
        });
        let mut bad_body = genesis(4, 1).encode();
        bad_body[0] = 2;
        let cases = [
            (
                genesis(5, 1).encode(),
                GenesisError::Committee(CommitteeError::NotThreeFPlusOne { n: 5 }),
            ),
            (
                genesis(4, 2).encode(),
                GenesisError::MemberSuite { index: 0, suite: 2 },
            ),
            (bad_key.encode(), GenesisError::MemberKey { index: 0 }),
            (bad_body, GenesisError::Body(body::GenesisError::Version(2))),
        ];
        for (bytes, expected) in cases {
            let before = ctx.auditor().state();
            let refused = TestStore::create(ctx.child("bad"), &layout("bad"), &bytes).await;
            assert!(
                matches!(&refused, Err(Error::Genesis(e)) if *e == expected),
                "{expected:?}"
            );
            assert_eq!(
                ctx.auditor().state(),
                before,
                "{expected:?} touched storage"
            );
        }
        // `admit` alone refuses a hand-built record whose members do not read.
        let mut cut = genesis(4, 1);
        cut.committee_record.pop();
        assert!(matches!(
            genesis::admit(&cut),
            Err(GenesisError::Record(body::GenesisError::Truncated { .. }))
        ));
        // The auditor does see storage: the same layout then creates.
        let before = ctx.auditor().state();
        TestStore::create(ctx.child("good"), &layout("bad"), &genesis(4, 1).encode())
            .await
            .unwrap();
        assert_ne!(ctx.auditor().state(), before);
    });
}

/// The state keys `g`'s accounts and payouts can have: every kind's tagged key of each.
fn tagged_keys(g: &Genesis) -> BTreeSet<Key> {
    let addresses = g
        .accounts
        .iter()
        .map(|a| a.address)
        .chain(g.payouts.iter().copied());
    addresses
        .flat_map(|a| Record::ALL.map(|kind| Key::new(kind.key(a.hash()))))
        .collect()
}

/// A2: every key genesis writes is a tagged key of one of its accounts or payouts. Codex's
/// alias (M1 PR 2a, round 1): a keyless account, or a payout, whose address is the keyed
/// account's key-record key keeps its own leaf, and the keyed account keeps its key record.
#[test]
fn every_state_key_is_tagged() {
    run(|ctx| async move {
        let base = genesis(4, 1);
        let keyed = base.accounts.iter().find(|a| a.keys.is_some()).unwrap();
        let alias = Address::from_hash(Record::Keys.key(keyed.address.hash()));
        let mut as_account = base.clone();
        as_account.accounts.push(GenesisAccount {
            address: alias,
            balance: 777,
            keys: None,
        });
        as_account
            .accounts
            .sort_by(|a, b| a.address.hash().cmp(b.address.hash()));
        let mut as_payout = base.clone();
        as_payout.payouts[1] = alias;
        for (n, (g, balance)) in [(as_account, 777), (as_payout, 0)].into_iter().enumerate() {
            let tagged = tagged_keys(&g);
            for key in genesis::changes(&g).keys() {
                assert!(tagged.contains(key), "case {n}: untagged key {key:?}");
            }
            let label = format!("alias{n}");
            let store = TestStore::create(ctx.child("alias"), &layout(&label), &g.encode())
                .await
                .unwrap();
            let state = store.state();
            let read = |a: Address| async move {
                let leaf = state.get(&leaf_key(&a)).await.unwrap();
                let keys = state.get(&key_record_key(&a)).await.unwrap();
                records::account(&a, leaf.as_deref(), keys.as_deref())
                    .unwrap()
                    .unwrap()
            };
            assert!(read(keyed.address).await.keys.is_some(), "case {n}");
            assert_eq!(read(alias).await.leaf.balance, balance, "case {n}");
        }
    });
}

/// P2's largest genesis (127 members and payouts, 512 accounts, every one with keys) creates:
/// its changes fit the WAL entry's bounds.
#[test]
fn largest_genesis_creates() {
    run(|ctx| async move {
        let recovery = SlhSigningKey::from_seed(&[9; 48], SlhPurpose::AccountRecovery).public_key();
        let mut accounts: Vec<GenesisAccount> = (0..ACCOUNTS_MAX as u16)
            .map(|i| {
                let mut seed = [7u8; 64];
                seed[..2].copy_from_slice(&i.to_be_bytes());
                let spending =
                    CompositeSigningKey::from_bytes(&seed, CompositePurpose::AccountSpending)
                        .unwrap();
                GenesisAccount {
                    address: Address::wallet_account(&spending.public_key(), &recovery),
                    balance: 1_000,
                    keys: Some(Keys {
                        public_key: *spending.public_key().as_bytes(),
                        recovery: fingerprint(&recovery),
                    }),
                }
            })
            .collect();
        accounts.sort_by(|a, b| a.address.hash().cmp(b.address.hash()));
        let mut g = genesis(COMMITTEE_MAX as u8, 1);
        g.accounts = accounts;
        let changes = genesis::changes(&g);
        assert_eq!(changes.len(), 2 * ACCOUNTS_MAX + COMMITTEE_MAX);
        let store = TestStore::create(ctx.child("max"), &layout("max"), &g.encode())
            .await
            .unwrap();
        assert_eq!(store.published().tip().header.height, 0);
    });
}
