//! Tests for fingerprints and addresses (spec A1–A3).

use bech32::{Bech32, Bech32m, ByteIterExt, Checksum, Fe32, Fe32IterExt, Hrp};
use serde_json::{Value, json};

use super::*;
use crate::kdf::{Network, Phrase, account_recovery_key, account_spending_key};
use crate::testutil::*;

/// The `kdf.json` account phrase.
const ACCOUNT: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";

/// Any HRP, checksum, type and 5-bit data, so the vectors can hold every malformed variant.
fn bech<Ck: Checksum>(hrp: &str, ty: Fe32, fes: &[Fe32]) -> String {
    fes.iter()
        .copied()
        .with_checksum::<Ck>(&Hrp::parse(hrp).unwrap())
        .with_witness_version(ty)
        .chars()
        .collect()
}

fn fes(bytes: &[u8]) -> Vec<Fe32> {
    bytes.iter().copied().bytes_to_fes().collect()
}

fn addresses_json() -> Value {
    let seed = Phrase::parse(ACCOUNT).unwrap().seed();
    let mut accounts = Vec::new();
    for index in [0u32, 1] {
        let spending = account_spending_key(&seed, Network::Testnet, index).unwrap();
        let recovery = account_recovery_key(&seed, Network::Testnet, index).unwrap();
        let addr = Address::wallet_account(&spending.public_key(), &recovery.public_key());
        accounts.push(json!({
            "index": index,
            "spending_public_key": hex(spending.public_key().as_bytes()),
            "recovery_public_key": hex(&recovery.public_key().as_bytes()),
            "recovery_fingerprint": hex(&fingerprint(&recovery.public_key())),
            "address_hash": hex(addr.hash()),
            "address": addr.encode(),
        }));
    }
    let good = accounts[0]["address"].as_str().unwrap().to_string();
    let hash = unhex(accounts[0]["address_hash"].as_str().unwrap());
    let data = fes(&hash);
    let mut mixed = good.clone().into_bytes();
    mixed[5] = mixed[5].to_ascii_uppercase();
    let mut wrong_char = good.clone().into_bytes();
    wrong_char[20] = if wrong_char[20] == b'q' { b'p' } else { b'q' };
    let mut padded = data.clone();
    let last = padded.len() - 1;
    padded[last] = Fe32::try_from(padded[last].to_u8() | 1).unwrap();
    let rejects = [
        ("upper case", good.to_uppercase(), "address case"),
        (
            "mixed case",
            String::from_utf8(mixed).unwrap(),
            "address case",
        ),
        (
            "another HRP",
            bech::<Bech32m>("x", Fe32::Q, &data),
            "address HRP",
        ),
        (
            "Bech32 checksum",
            bech::<Bech32>("k", Fe32::Q, &data),
            "address checksum",
        ),
        (
            "one wrong character",
            String::from_utf8(wrong_char).unwrap(),
            "address checksum",
        ),
        (
            "contract type",
            bech::<Bech32m>("k", Fe32::P, &data),
            "address type",
        ),
        (
            "unknown type",
            bech::<Bech32m>("k", Fe32::Z, &data),
            "address type",
        ),
        (
            "short hash",
            bech::<Bech32m>("k", Fe32::Q, &fes(&hash[..31])),
            "address length",
        ),
        (
            "long hash",
            bech::<Bech32m>("k", Fe32::Q, &fes(&[&hash[..], &[0]].concat())),
            "address length",
        ),
        (
            "non-zero padding",
            bech::<Bech32m>("k", Fe32::Q, &padded),
            "address padding",
        ),
    ];
    let rejects: Vec<Value> = rejects
        .iter()
        .map(|(name, s, kind)| json!({"name": name, "address": s, "error": kind}))
        .collect();
    json!({
        "source": "Kestrel crypto spec A1-A2: the kdf.json account phrase, testnet, indices 0 and 1",
        "phrase": ACCOUNT, "accounts": accounts, "reject": rejects,
    })
}

#[test]
fn address_vectors() {
    let v = load("addresses.json");
    assert_eq!(v, addresses_json(), "vectors drifted from the code");
    for a in v["accounts"].as_array().unwrap() {
        let s = field(a, "address");
        assert_eq!(s.len(), ADDRESS_LEN);
        assert!(s.starts_with("k1q"), "{s}");
        // The fingerprint and hash, recomputed from the spec's byte layout.
        let rpk = unhex(field(a, "recovery_public_key"));
        let fpr = sha256(&[b"KESTREL-FPR", &[0x01, 0x01], &rpk]);
        assert_eq!(hex(&fpr), field(a, "recovery_fingerprint"));
        let spk = unhex(field(a, "spending_public_key"));
        let h = sha256(&[b"KESTREL-ADDR", &[0x00, 0x00, 0x01], &spk, &fpr]);
        assert_eq!(hex(&h), field(a, "address_hash"));
        assert_eq!(
            hex(Address::decode(s).unwrap().hash()),
            field(a, "address_hash")
        );
    }
    for r in v["reject"].as_array().unwrap() {
        let err = Address::decode(field(r, "address")).unwrap_err();
        assert_eq!(err.kind(), field(r, "error"), "{}", field(r, "name"));
    }
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

/// Decoding then re-encoding gives back exactly the input, for many hashes, and decode rejects
/// every single-character change.
#[test]
fn address_roundtrip() {
    for n in 0u32..200 {
        let hash = sha256(&[b"roundtrip", &n.to_be_bytes()]);
        let a = Address::from_hash(hash);
        let s = a.encode();
        assert_eq!(s.len(), ADDRESS_LEN);
        assert_eq!(Address::decode(&s), Ok(a));
        assert_eq!(Address::decode(&s).unwrap().encode(), s);
        let mut b = s.clone().into_bytes();
        let i = 3 + hash[0] as usize % (ADDRESS_LEN - 3);
        b[i] = if b[i] == b'x' { b'y' } else { b'x' };
        assert!(Address::decode(core::str::from_utf8(&b).unwrap()).is_err());
    }
    assert_eq!(Address::decode("").unwrap_err().kind(), "address length");
    let non_ascii = format!("k1é{}", "q".repeat(ADDRESS_LEN - 4));
    assert_eq!(non_ascii.len(), ADDRESS_LEN);
    assert_eq!(
        Address::decode(&non_ascii).unwrap_err().kind(),
        "address encoding"
    );
}

#[test]
#[ignore = "regenerates the published vectors; run only with a spec change"]
fn regenerate_vectors() {
    store("addresses.json", &addresses_json());
}
