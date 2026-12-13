//! Genesis body tests (protocol P5, the body part; P2's `account_count`) and the
//! `protocol-genesis.json` vector.

use crate::{
    alloc_count::allocations,
    fixtures::{hex, spending, unhex},
    genesis::{
        ACCOUNTS_MAX, EPOCH_LENGTH_M1, Genesis, GenesisAccount, GenesisError, chain_id,
        committee_hash,
    },
    tx::Keys,
};
use commonware_cryptography::{Hasher as _, Sha256};
use kestrel_crypto::{
    address::{Address, fingerprint},
    composite::{CompositePurpose, CompositeSigningKey},
    slh::{SlhPurpose, SlhSigningKey},
};
use serde_json::{Value as Json, json};

const VECTOR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/protocol-genesis.json");
/// Offsets in the fixture's body (4 members).
const L_AT: usize = 9;
const RECORD_AT: usize = 41;
const RECORD_EPOCH_AT: usize = RECORD_AT + 1;
const ACTIVATION_AT: usize = RECORD_AT + 9;
const COUNT_AT: usize = RECORD_AT + 17;
const MEMBERS: usize = 4;
const ACCOUNT_COUNT_AT: usize = RECORD_AT + 19 + 1_354 * MEMBERS + 32 * MEMBERS;
const ACCOUNTS_AT: usize = ACCOUNT_COUNT_AT + 4;

fn hash(tag: &[u8], i: u64) -> [u8; 32] {
    Sha256::hash(&[tag, &i.to_be_bytes()]).0
}

/// Epoch 0's record: `MEMBERS` validator keys in ascending key order, weight 100 each.
fn record() -> Vec<u8> {
    let mut keys: Vec<[u8; 1_344]> = (0..MEMBERS as u8)
        .map(|i| {
            let k =
                CompositeSigningKey::from_bytes(&[i + 1; 64], CompositePurpose::ValidatorConsensus);
            *k.unwrap().public_key().as_bytes()
        })
        .collect();
    keys.sort();
    let mut out = vec![1];
    out.extend_from_slice(&0u64.to_be_bytes());
    out.extend_from_slice(&1u64.to_be_bytes());
    out.extend_from_slice(&(MEMBERS as u16).to_be_bytes());
    for key in keys {
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&key);
        out.extend_from_slice(&100u64.to_be_bytes());
    }
    out
}

/// An account holding first-send keys: the fixed spending key and SLH-DSA recovery key `seed`.
fn keyed(seed: u8, balance: u64) -> GenesisAccount {
    let recovery = SlhSigningKey::from_seed(&[seed; 48], SlhPurpose::AccountRecovery).public_key();
    GenesisAccount {
        address: Address::wallet_account(&spending().public_key(), &recovery),
        balance,
        keys: Some(Keys {
            public_key: *spending().public_key().as_bytes(),
            recovery: fingerprint(&recovery),
        }),
    }
}

/// `accounts` accounts in ascending address order: two with keys, the rest address hashes.
fn genesis(accounts: usize) -> Genesis {
    let mut list: Vec<GenesisAccount> = (0..accounts as u64 - 2)
        .map(|i| GenesisAccount {
            address: Address::from_hash(hash(b"account", i)),
            balance: 1_000_000 + i,
            keys: None,
        })
        .collect();
    list.extend([keyed(9, 5_000_000), keyed(10, 6_000_000)]);
    list.sort_by(|a, b| a.address.hash().cmp(b.address.hash()));
    Genesis {
        time_ms: 1_765_000_000_000,
        epoch_length: EPOCH_LENGTH_M1,
        fee_per_byte: 1,
        sig_fee: 2_000,
        creation_fee: 10_000,
        committee_record: record(),
        payouts: (0..MEMBERS as u64)
            .map(|i| Address::from_hash(hash(b"payout", i)))
            .collect(),
        accounts: list,
    }
}

fn set(mut bytes: Vec<u8>, at: usize, value: &[u8]) -> Vec<u8> {
    bytes[at..at + value.len()].copy_from_slice(value);
    bytes
}

/// The offset of account `i` in the fixture's body.
fn account_at(g: &Genesis, i: usize) -> usize {
    ACCOUNTS_AT
        + g.accounts[..i]
            .iter()
            .map(|a| 41 + a.keys.as_ref().map_or(0, |_| 1_378))
            .sum::<usize>()
}

fn keyed_index(g: &Genesis) -> usize {
    g.accounts.iter().position(|a| a.keys.is_some()).unwrap()
}

/// The first `i` whose account and the next one carry no keys.
fn unkeyed_pair(g: &Genesis) -> usize {
    (0..g.accounts.len() - 1)
        .find(|&i| g.accounts[i].keys.is_none() && g.accounts[i + 1].keys.is_none())
        .unwrap()
}

#[test]
fn genesis_512_accounts_round_trips() {
    let g = genesis(ACCOUNTS_MAX);
    let bytes = g.encode();
    assert_eq!(Genesis::decode(&bytes), Ok(g));
    assert_eq!(
        chain_id(&bytes).0,
        Sha256::hash(&[b"KESTREL-CHAIN-ID".as_slice(), &bytes]).0
    );
}

/// P5's body items, one refusal each.
#[test]
fn genesis_rules_rejected() {
    let g = genesis(8);
    let bytes = g.encode();
    let cases = rejections(&g, &bytes);
    assert_eq!(cases.len(), 18);
    for (name, edits, expected) in cases {
        assert_eq!(
            Genesis::decode(&apply(&bytes, &edits)),
            Err(expected),
            "{name}"
        );
    }
}

/// One change to a body: bytes replaced at an offset, bytes removed, or bytes appended.
enum Edit {
    Set(usize, Vec<u8>),
    Remove(usize, usize),
    Append(Vec<u8>),
}

fn apply(base: &[u8], edits: &[Edit]) -> Vec<u8> {
    let mut out = base.to_vec();
    for e in edits {
        match e {
            Edit::Set(at, bytes) => out[*at..*at + bytes.len()].copy_from_slice(bytes),
            Edit::Remove(at, len) => drop(out.drain(*at..*at + len)),
            Edit::Append(bytes) => out.extend_from_slice(bytes),
        }
    }
    out
}

fn edit_json(e: &Edit) -> Json {
    match e {
        Edit::Set(at, bytes) => json!({ "set_at": at, "bytes": hex(bytes) }),
        Edit::Remove(at, len) => json!({ "remove_at": at, "len": len }),
        Edit::Append(bytes) => json!({ "append": hex(bytes) }),
    }
}

/// The refusals the vector publishes, as `(name, edits to the body, error)`.
fn rejections(g: &Genesis, bytes: &[u8]) -> Vec<(&'static str, Vec<Edit>, GenesisError)> {
    use Edit::{Append, Remove, Set};
    let k = keyed_index(g);
    let keyed_at = account_at(g, k);
    let i = unkeyed_pair(g);
    let (first, second) = (account_at(g, i), account_at(g, i + 1));
    let (a, b) = (
        bytes[first..first + 32].to_vec(),
        bytes[second..second + 32].to_vec(),
    );
    let last = g.accounts.len() - 1;
    let fingerprint_at = keyed_at + 41 + 2 + 1_344;
    let payouts_at = ACCOUNT_COUNT_AT - 32 * MEMBERS;
    vec![
        ("version-2", vec![Set(0, vec![2])], GenesisError::Version(2)),
        (
            "epoch-length-not-2^63",
            vec![Set(L_AT, (EPOCH_LENGTH_M1 - 1).to_be_bytes().to_vec())],
            GenesisError::EpochLength(EPOCH_LENGTH_M1 - 1),
        ),
        (
            "record-version-2",
            vec![Set(RECORD_AT, vec![2])],
            GenesisError::RecordVersion(2),
        ),
        (
            "record-epoch-1",
            vec![Set(RECORD_EPOCH_AT, 1u64.to_be_bytes().to_vec())],
            GenesisError::RecordEpoch(1),
        ),
        (
            "activation-height-2",
            vec![Set(ACTIVATION_AT, 2u64.to_be_bytes().to_vec())],
            GenesisError::ActivationHeight(2),
        ),
        (
            "committee-3",
            vec![Set(COUNT_AT, 3u16.to_be_bytes().to_vec())],
            GenesisError::CommitteeSize(3),
        ),
        (
            "committee-128",
            vec![Set(COUNT_AT, 128u16.to_be_bytes().to_vec())],
            GenesisError::CommitteeSize(128),
        ),
        (
            // Payouts have no count of their own: bytes cut inside them are refused there.
            "payouts-cut",
            vec![Remove(payouts_at + 16, bytes.len() - payouts_at - 16)],
            GenesisError::Truncated {
                at: payouts_at,
                len: payouts_at + 16,
            },
        ),
        (
            "account-count-513",
            vec![Set(ACCOUNT_COUNT_AT, 513u32.to_be_bytes().to_vec())],
            GenesisError::AccountCount(513),
        ),
        (
            "accounts-equal",
            vec![Set(second, a.clone())],
            GenesisError::AccountOrder { index: i + 1 },
        ),
        (
            "accounts-descending",
            vec![Set(first, b), Set(second, a)],
            GenesisError::AccountOrder { index: i + 1 },
        ),
        (
            // The last balance, at the same offset with or without keys, passes u64.
            "balances-past-u64",
            vec![Set(
                account_at(g, last) + 32,
                u64::MAX.to_be_bytes().to_vec(),
            )],
            GenesisError::BalanceOverflow { index: last },
        ),
        (
            "keys-flag-2",
            vec![Set(keyed_at + 40, vec![2])],
            GenesisError::KeysFlag { index: k, flag: 2 },
        ),
        (
            "key-suite-2",
            vec![Set(keyed_at + 41, 2u16.to_be_bytes().to_vec())],
            GenesisError::KeySuite { index: k, suite: 2 },
        ),
        (
            "keys-not-the-account",
            vec![Set(fingerprint_at, vec![bytes[fingerprint_at] ^ 1])],
            GenesisError::KeysNotAccount { index: k },
        ),
        (
            "trailing-byte",
            vec![Append(vec![0])],
            GenesisError::Trailing(1),
        ),
        (
            // The last account has no keys: its last byte is `keys_flag`.
            "truncated",
            vec![Remove(bytes.len() - 1, 1)],
            GenesisError::Truncated {
                at: bytes.len() - 1,
                len: bytes.len() - 1,
            },
        ),
        (
            // One account whose keys hash to it but whose Ed25519 half is the identity, a
            // small-order point: refused as a key, not as another account's keys.
            "key-invalid",
            vec![
                Set(ACCOUNT_COUNT_AT, 1u32.to_be_bytes().to_vec()),
                Remove(ACCOUNTS_AT, bytes.len() - ACCOUNTS_AT),
                Append(invalid_key_account()),
            ],
            GenesisError::KeyInvalid { index: 0 },
        ),
    ]
}

/// A1 written out: `H("KESTREL-ADDR" ‖ type 0 ‖ suite 0x0001 ‖ spending key ‖ fingerprint)`.
fn a1(public_key: &[u8], recovery: &[u8; 32]) -> [u8; 32] {
    Sha256::hash(&[
        b"KESTREL-ADDR".as_slice(),
        &[0],
        &[0, 1],
        public_key,
        recovery,
    ])
    .0
}

/// An account's bytes: its keys' Ed25519 half replaced by the identity, its address A1 of
/// those keys.
fn invalid_key_account() -> Vec<u8> {
    let valid = keyed(9, 5_000_000);
    let mut keys = valid.keys.unwrap();
    assert_eq!(&a1(&keys.public_key, &keys.recovery), valid.address.hash());
    keys.public_key[1_312..].copy_from_slice(&{
        let mut identity = [0u8; 32];
        identity[0] = 1;
        identity
    });
    let mut out = a1(&keys.public_key, &keys.recovery).to_vec();
    out.extend_from_slice(&5_000_000u64.to_be_bytes());
    out.push(1);
    keys.write(&mut out);
    out
}

/// The record's members read back as written, and its hash is `H("KESTREL-COMMITTEE", record)`.
/// A hand-built record is refused unless its head holds and its declared count fills it exactly.
#[test]
fn record_members_and_hash() {
    let g = genesis(8);
    let members = g.members().unwrap();
    assert_eq!(members.len(), MEMBERS);
    let record = record();
    for (i, m) in members.iter().enumerate() {
        let at = 19 + 1_354 * i;
        assert_eq!(m.suite, 1);
        assert_eq!(&m.public_key[..], &record[at + 2..at + 2 + 1_344]);
        assert_eq!(m.weight, 100);
    }
    assert_eq!(
        committee_hash(&record),
        Sha256::hash(&[b"KESTREL-COMMITTEE".as_slice(), &record])
    );
    let mut cut = g.clone();
    cut.committee_record.pop();
    assert!(matches!(cut.members(), Err(GenesisError::Truncated { .. })));
    let mut short = g.clone();
    short.committee_record.truncate(19 + 1_354 * (MEMBERS - 1));
    assert!(matches!(
        short.members(),
        Err(GenesisError::Truncated { .. })
    ));
    let mut long = g.clone();
    long.committee_record
        .extend_from_slice(&record[19..19 + 1_354]);
    assert_eq!(long.members(), Err(GenesisError::Trailing(1_354)));
    let count = |n: u16| {
        let mut c = g.clone();
        c.committee_record[17..19].copy_from_slice(&n.to_be_bytes());
        c.members()
    };
    assert!(matches!(count(5), Err(GenesisError::Truncated { .. })));
    assert_eq!(count(3), Err(GenesisError::CommitteeSize(3)));
    let mut version = g.clone();
    version.committee_record[0] = 2;
    assert_eq!(version.members(), Err(GenesisError::RecordVersion(2)));
}

/// An unknown key suite is refused even when the keys after it are cut.
#[test]
fn key_suite_refused_before_keys_are_read() {
    let g = genesis(8);
    let (k, suite_at) = (keyed_index(&g), account_at(&g, keyed_index(&g)) + 41);
    let bytes = set(g.encode(), suite_at, &2u16.to_be_bytes());
    assert_eq!(
        Genesis::decode(&bytes[..suite_at + 2]),
        Err(GenesisError::KeySuite { index: k, suite: 2 })
    );
}

/// P2: an `account_count` over 512 is refused before anything is allocated.
#[test]
fn account_count_bounded_before_allocation() {
    let bytes = set(
        genesis(8).encode(),
        ACCOUNT_COUNT_AT,
        &u32::MAX.to_be_bytes(),
    );
    let (got, allocated) = allocations(|| Genesis::decode(&bytes));
    assert_eq!(got, Err(GenesisError::AccountCount(u32::MAX as usize)));
    assert_eq!(allocated, 0);
}

/// Every proper prefix is refused.
#[test]
fn every_truncation_rejected() {
    let bytes = genesis(4).encode();
    for len in 0..bytes.len() {
        assert!(Genesis::decode(&bytes[..len]).is_err(), "{len}");
    }
}

fn genesis_vector() -> Json {
    let g = genesis(ACCOUNTS_MAX);
    let bytes = g.encode();
    let small = genesis(8).encode();
    let rejected: Vec<Json> = rejections(&genesis(8), &small)
        .into_iter()
        .map(|(name, edits, error)| {
            let edits: Vec<Json> = edits.iter().map(edit_json).collect();
            json!({ "name": name, "edits": edits, "error": format!("{error:?}") })
        })
        .collect();
    json!({
        "description": "Protocol spec P5, the genesis body (the genesis header, coding \
            commitment and first child come in M1 PR 2): a valid body with 4 members and 512 \
            accounts, two of them with first-send keys, and its chain_id. Then one rejection per \
            rule, each a list of edits to small_genesis (a valid body with 8 accounts): bytes set \
            at an offset, bytes removed, or bytes appended; with the decoder's error.",
        "genesis": hex(&bytes),
        "chain_id": hex(&chain_id(&bytes).0),
        "small_genesis": hex(&small),
        "rejected": rejected,
    })
}

#[test]
fn vectors_match() {
    let stored: Json = serde_json::from_str(&std::fs::read_to_string(VECTOR).unwrap()).unwrap();
    assert_eq!(stored, genesis_vector());
    let bytes = unhex(stored["genesis"].as_str().unwrap());
    assert_eq!(
        Genesis::decode(&bytes).unwrap().accounts.len(),
        ACCOUNTS_MAX
    );
    assert!(Genesis::decode(&unhex(stored["small_genesis"].as_str().unwrap())).is_ok());
}

#[test]
#[ignore = "regenerates vectors/protocol-genesis.json; run only with a spec change"]
fn regenerate_vectors() {
    std::fs::write(
        VECTOR,
        serde_json::to_string_pretty(&genesis_vector()).unwrap() + "\n",
    )
    .unwrap();
}
