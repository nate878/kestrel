//! Transaction tests (protocol P1–P3) and the `protocol-transaction.json` vector.

use crate::tx::{KEYS_BYTES, Keys, TX_MAX, TX_MIN, Transaction, Transfer, TxError};
use commonware_cryptography::sha256::Digest;
use kestrel_crypto::{
    address::{Address, fingerprint},
    composite::{CompositePublicKey, CompositePurpose, CompositeSigningKey, SIGNATURE_LEN},
    context::{ChainId, CompositeContext, CompositeRole},
    id::message_id,
    slh::{SlhPurpose, SlhSigningKey},
};
use serde_json::{Value as Json, json};

const VECTOR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/vectors/protocol-transaction.json"
);
const CHAIN: ChainId = ChainId([0xc4; 32]);
/// Offsets in a transfer without keys.
const TYPE_AT: usize = 33;
const KEYS_FLAG_AT: usize = 123;
const PAYLOAD_LEN_AT: usize = 124;
const AUTH_SUITE_AT: usize = 176;
/// The keys' suite, in a transfer with keys.
const KEY_SUITE_AT: usize = 124;

fn spending() -> CompositeSigningKey {
    CompositeSigningKey::from_bytes(&[7; 64], CompositePurpose::AccountSpending).unwrap()
}

fn tx_ctx() -> CompositeContext {
    CompositeContext::new(CompositeRole::Tx, &CHAIN)
}

/// A signed transfer from the wallet account of the fixed keys, with or without first-send keys.
fn transfer(keys: bool) -> Transaction {
    let spending = spending();
    let recovery = SlhSigningKey::from_seed(&[9; 48], SlhPurpose::AccountRecovery).public_key();
    let mut tx = Transaction {
        chain_id: CHAIN,
        sender: Address::wallet_account(&spending.public_key(), &recovery),
        nonce: 3,
        recent: Digest::from([0x5e; 32]),
        max_fee_per_byte: 10,
        tip: 1,
        keys: keys.then(|| Keys {
            public_key: *spending.public_key().as_bytes(),
            recovery: fingerprint(&recovery),
        }),
        transfer: Transfer {
            recipient: Address::from_hash([0xa1; 32]),
            amount: 1_000,
            reference: 42,
        },
        signature: [0; SIGNATURE_LEN],
    };
    tx.signature = spending.sign(&tx_ctx(), &tx.message()).unwrap();
    tx
}

fn set(mut bytes: Vec<u8>, at: usize, value: &[u8]) -> Vec<u8> {
    bytes[at..at + value.len()].copy_from_slice(value);
    bytes
}

#[test]
fn transfer_round_trips() {
    for (keys, len) in [(false, TX_MIN), (true, TX_MIN + KEYS_BYTES)] {
        let tx = transfer(keys);
        let bytes = tx.encode();
        assert_eq!(bytes.len(), len);
        assert_eq!(Transaction::decode(&bytes), Ok(tx));
    }
    assert_eq!(TX_MIN, 2_662);
    assert_eq!(TX_MIN + KEYS_BYTES, 4_040);
}

/// P3: the ID is I1 over M, every byte before `signature`; two valid signatures of one M (hedged
/// signing) give two encodings and one ID.
#[test]
fn tx_id_ignores_signature() {
    let a = transfer(true);
    let mut b = a.clone();
    b.signature = spending().sign(&tx_ctx(), &b.message()).unwrap();
    assert_ne!(a.signature, b.signature);
    for tx in [&a, &b] {
        spending()
            .public_key()
            .verify(&tx_ctx(), &tx.message(), &tx.signature)
            .unwrap();
    }
    assert_ne!(a.encode(), b.encode());
    assert_eq!(a.id(), b.id());
    let bytes = a.encode();
    let m = &bytes[..bytes.len() - SIGNATURE_LEN];
    assert_eq!(a.message(), m);
    assert_eq!(a.id(), message_id(&tx_ctx(), m));
}

#[test]
fn version_2_rejected() {
    let bytes = set(transfer(false).encode(), 0, &[2]);
    assert_eq!(Transaction::decode(&bytes), Err(TxError::Version(2)));
}

#[test]
fn tip_receipt_type_refused() {
    let bytes = set(transfer(false).encode(), TYPE_AT, &[0, 0]);
    assert_eq!(Transaction::decode(&bytes), Err(TxError::Type(0)));
}

#[test]
fn reserved_type_refused() {
    for t in [
        0x0002u16, 0x0005, 0x0010, 0x0012, 0x0020, 0x0021, 0x0100, 0x01ff,
    ] {
        let bytes = set(transfer(false).encode(), TYPE_AT, &t.to_be_bytes());
        assert_eq!(Transaction::decode(&bytes), Err(TxError::Type(t)));
    }
}

#[test]
fn keys_flag_2_rejected() {
    let base = transfer(false).encode();
    for flag in 2..=u8::MAX {
        let bytes = set(base.clone(), KEYS_FLAG_AT, &[flag]);
        assert_eq!(Transaction::decode(&bytes), Err(TxError::KeysFlag(flag)));
    }
}

#[test]
fn unknown_suite_rejected() {
    for suite in [0x0000u16, 0x0002, 0x0101] {
        let keyed = set(transfer(true).encode(), KEY_SUITE_AT, &suite.to_be_bytes());
        assert_eq!(Transaction::decode(&keyed), Err(TxError::KeySuite(suite)));
        let auth = set(
            transfer(false).encode(),
            AUTH_SUITE_AT,
            &suite.to_be_bytes(),
        );
        assert_eq!(Transaction::decode(&auth), Err(TxError::AuthSuite(suite)));
    }
}

#[test]
fn payload_len_mismatch_rejected() {
    for len in [0u32, 47, 49, u32::MAX] {
        let bytes = set(transfer(false).encode(), PAYLOAD_LEN_AT, &len.to_be_bytes());
        assert_eq!(Transaction::decode(&bytes), Err(TxError::PayloadLen(len)));
    }
}

#[test]
fn trailing_byte_rejected() {
    for keys in [false, true] {
        let mut bytes = transfer(keys).encode();
        bytes.push(0);
        assert_eq!(Transaction::decode(&bytes), Err(TxError::Trailing(1)));
    }
}

/// Every proper prefix is refused as truncated, never read past its end.
#[test]
fn every_truncation_rejected() {
    for keys in [false, true] {
        let bytes = transfer(keys).encode();
        for len in 0..bytes.len() {
            let got = Transaction::decode(&bytes[..len]);
            assert!(
                matches!(got, Err(TxError::Truncated { len: l, .. }) if l == len),
                "{len}: {got:?}"
            );
        }
    }
}

/// P2: an input over `TX_MAX` is refused on its length alone; one of exactly `TX_MAX` bytes is
/// read, and refused only for its trailing bytes.
#[test]
fn over_tx_max_rejected() {
    let mut bytes = transfer(true).encode();
    bytes.resize(TX_MAX, 0);
    assert_eq!(
        Transaction::decode(&bytes),
        Err(TxError::Trailing(TX_MAX - TX_MIN - KEYS_BYTES))
    );
    bytes.resize(TX_MAX + 1, 0);
    assert_eq!(
        Transaction::decode(&bytes),
        Err(TxError::TooLong(TX_MAX + 1))
    );
    assert_eq!(
        Transaction::decode(&vec![0; usize::from(u16::MAX)]),
        Err(TxError::TooLong(usize::from(u16::MAX)))
    );
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// Each rejection: a name, its bytes and the error the decoder gives.
fn rejections() -> Vec<(&'static str, Vec<u8>)> {
    let plain = transfer(false).encode();
    let keyed = transfer(true).encode();
    let mut trailing = plain.clone();
    trailing.push(0);
    let mut over = plain.clone();
    over.resize(TX_MAX + 1, 0);
    vec![
        ("version-2", set(plain.clone(), 0, &[2])),
        ("tip-receipt-type", set(plain.clone(), TYPE_AT, &[0, 0])),
        ("reserved-type-0002", set(plain.clone(), TYPE_AT, &[0, 2])),
        (
            "reserved-type-0010",
            set(plain.clone(), TYPE_AT, &[0, 0x10]),
        ),
        (
            "reserved-type-0020",
            set(plain.clone(), TYPE_AT, &[0, 0x20]),
        ),
        ("reserved-type-0100", set(plain.clone(), TYPE_AT, &[1, 0])),
        ("keys-flag-2", set(plain.clone(), KEYS_FLAG_AT, &[2])),
        ("key-suite-0002", set(keyed.clone(), KEY_SUITE_AT, &[0, 2])),
        ("key-suite-slh-dsa", set(keyed, KEY_SUITE_AT, &[1, 1])),
        (
            "payload-len-49",
            set(plain.clone(), PAYLOAD_LEN_AT, &49u32.to_be_bytes()),
        ),
        (
            "auth-suite-0002",
            set(plain.clone(), AUTH_SUITE_AT, &[0, 2]),
        ),
        ("trailing-byte", trailing),
        ("truncated-signature", plain[..plain.len() - 1].to_vec()),
        ("over-tx-max", over),
    ]
}

fn transaction_vector() -> Json {
    let plain = transfer(false);
    let mut resigned = plain.clone();
    resigned.signature = spending().sign(&tx_ctx(), &resigned.message()).unwrap();
    let keyed = transfer(true);
    let valid = [
        ("transfer", plain),
        ("transfer-second-signature", resigned),
        ("transfer-with-keys", keyed),
    ]
    .map(|(name, tx)| {
        json!({
            "name": name,
            "public_key": hex(spending().public_key().as_bytes()),
            "tx": hex(&tx.encode()),
            "id": hex(&tx.id()),
        })
    });
    let rejected: Vec<Json> = rejections()
        .into_iter()
        .map(|(name, bytes)| {
            let error = Transaction::decode(&bytes).unwrap_err();
            json!({ "name": name, "tx": hex(&bytes), "error": format!("{error:?}") })
        })
        .collect();
    json!({
        "description": "Protocol spec P1-P3: transfers with and without first-send keys, each \
            with its I1 ID and the composite public key its signature verifies under \
            (ctx(tx, chain_id)). transfer-second-signature is transfer's M with a second valid \
            signature: other bytes, the same ID (P3). Then one rejection per rule, with the \
            decoder's error. \
            Signatures are hedged, so a regenerated file has new signature bytes and the same IDs.",
        "chain_id": hex(&CHAIN.0),
        "valid": valid,
        "rejected": rejected,
    })
}

/// Every valid entry decodes, re-encodes to itself, has its ID and verifies; every rejection
/// gives its error.
#[test]
fn vectors_match() {
    let stored: Json = serde_json::from_str(&std::fs::read_to_string(VECTOR).unwrap()).unwrap();
    assert_eq!(stored["chain_id"], hex(&CHAIN.0));
    let valid = stored["valid"].as_array().unwrap();
    assert_eq!(valid.len(), 3);
    for v in valid {
        let bytes = unhex(v["tx"].as_str().unwrap());
        let tx = Transaction::decode(&bytes).unwrap();
        assert_eq!(tx.encode(), bytes);
        assert_eq!(hex(&tx.id()), v["id"].as_str().unwrap());
        let key = CompositePublicKey::from_bytes(&unhex(v["public_key"].as_str().unwrap()));
        key.unwrap()
            .verify(&tx_ctx(), &tx.message(), &tx.signature)
            .unwrap();
    }
    let rejected = stored["rejected"].as_array().unwrap();
    assert_eq!(rejected.len(), rejections().len());
    for r in rejected {
        let got = Transaction::decode(&unhex(r["tx"].as_str().unwrap())).unwrap_err();
        assert_eq!(
            format!("{got:?}"),
            r["error"].as_str().unwrap(),
            "{}",
            r["name"]
        );
    }
    // P3: transfer and its second signature share M and the ID, not the bytes.
    let (a, b) = (&valid[0], &valid[1]);
    assert_ne!(a["tx"], b["tx"]);
    assert_eq!(a["id"], b["id"]);
    let m = |v: &Json| {
        Transaction::decode(&unhex(v["tx"].as_str().unwrap()))
            .unwrap()
            .message()
    };
    assert_eq!(m(a), m(b));
    // The IDs do not depend on the signatures, so the fixed keys always give these.
    let expected = transaction_vector();
    for (v, e) in valid.iter().zip(expected["valid"].as_array().unwrap()) {
        assert_eq!(v["id"], e["id"]);
    }
}

#[test]
#[ignore = "regenerates vectors/protocol-transaction.json; run only with a spec change"]
fn regenerate_vectors() {
    std::fs::write(
        VECTOR,
        serde_json::to_string_pretty(&transaction_vector()).unwrap() + "\n",
    )
    .unwrap();
}
