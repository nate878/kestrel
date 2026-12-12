//! Genesis body tests (protocol P5, the body part; P2's `account_count`) and the
//! `protocol-genesis.json` vector.

use crate::{
    alloc_count::allocations,
    fixtures::{hex, spending, unhex},
    genesis::{ACCOUNTS_MAX, EPOCH_LENGTH_M1, Genesis, GenesisAccount, GenesisError, chain_id},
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

/// P5's body items, one refusal each. Where the error depends on how the bytes reframe (a
/// missing payout, a cut), any refusal passes and the vector records the decoder's error.
#[test]
fn genesis_rules_rejected() {
    let g = genesis(8);
    let bytes = g.encode();
    let cases = rejections(&g, &bytes);
    assert_eq!(cases.len(), 17);
    for (name, edits, expected) in cases {
        let got = Genesis::decode(&apply(&bytes, &edits));
        match expected {
            Some(e) => assert_eq!(got, Err(e), "{name}"),
            None => assert!(got.is_err(), "{name}"),
        }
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
fn rejections(g: &Genesis, bytes: &[u8]) -> Vec<(&'static str, Vec<Edit>, Option<GenesisError>)> {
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
    vec![
        (
            "version-2",
            vec![Set(0, vec![2])],
            Some(GenesisError::Version(2)),
        ),
        (
            "epoch-length-not-2^63",
            vec![Set(L_AT, (EPOCH_LENGTH_M1 - 1).to_be_bytes().to_vec())],
            Some(GenesisError::EpochLength(EPOCH_LENGTH_M1 - 1)),
        ),
        (
            "record-version-2",
            vec![Set(RECORD_AT, vec![2])],
            Some(GenesisError::RecordVersion(2)),
        ),
        (
            "record-epoch-1",
            vec![Set(RECORD_EPOCH_AT, 1u64.to_be_bytes().to_vec())],
            Some(GenesisError::RecordEpoch(1)),
        ),
        (
            "activation-height-2",
            vec![Set(ACTIVATION_AT, 2u64.to_be_bytes().to_vec())],
            Some(GenesisError::ActivationHeight(2)),
        ),
        (
            "committee-3",
            vec![Set(COUNT_AT, 3u16.to_be_bytes().to_vec())],
            Some(GenesisError::CommitteeSize(3)),
        ),
        (
            "committee-128",
            vec![Set(COUNT_AT, 128u16.to_be_bytes().to_vec())],
            Some(GenesisError::CommitteeSize(128)),
        ),
        (
            "one-payout-short",
            vec![Remove(ACCOUNT_COUNT_AT - 32, 32)],
            None,
        ),
        (
            "account-count-513",
            vec![Set(ACCOUNT_COUNT_AT, 513u32.to_be_bytes().to_vec())],
            Some(GenesisError::AccountCount(513)),
        ),
        (
            "accounts-equal",
            vec![Set(second, a.clone())],
            Some(GenesisError::AccountOrder { index: i + 1 }),
        ),
        (
            "accounts-descending",
            vec![Set(first, b), Set(second, a)],
            Some(GenesisError::AccountOrder { index: i + 1 }),
        ),
        (
            // The last balance, at the same offset with or without keys, passes u64.
            "balances-past-u64",
            vec![Set(
                account_at(g, last) + 32,
                u64::MAX.to_be_bytes().to_vec(),
            )],
            Some(GenesisError::BalanceOverflow { index: last }),
        ),
        (
            "keys-flag-2",
            vec![Set(keyed_at + 40, vec![2])],
            Some(GenesisError::KeysFlag { index: k, flag: 2 }),
        ),
        (
            "key-suite-2",
            vec![Set(keyed_at + 41, 2u16.to_be_bytes().to_vec())],
            Some(GenesisError::KeySuite { index: k, suite: 2 }),
        ),
        (
            "keys-not-the-account",
            vec![Set(fingerprint_at, vec![bytes[fingerprint_at] ^ 1])],
            Some(GenesisError::KeysNotAccount { index: k }),
        ),
        (
            "trailing-byte",
            vec![Append(vec![0])],
            Some(GenesisError::Trailing(1)),
        ),
        ("truncated", vec![Remove(bytes.len() - 1, 1)], None),
    ]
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
        .map(|(name, edits, _)| {
            let error = Genesis::decode(&apply(&small, &edits)).unwrap_err();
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
