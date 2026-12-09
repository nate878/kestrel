//! Tests for key derivation (spec K1–K3).

use super::*;
use crate::testutil::*;
use serde_json::{Value, json};

const ABANDON_ART: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";

#[test]
fn bip39_reference_vectors() {
    let v = load("bip39-trezor.json");
    let pass = field(&v, "passphrase");
    for e in v["entries"].as_array().unwrap() {
        let phrase = Phrase::parse(field(e, "phrase")).unwrap();
        let entropy: [u8; 32] = unhex(field(e, "entropy")).try_into().unwrap();
        assert_eq!(
            Phrase::from_entropy(&entropy).unwrap().as_str(),
            field(e, "phrase")
        );
        assert_eq!(hex(&*phrase.seed_with_passphrase(pass).0), field(e, "seed"));
    }
}

#[test]
fn seed_matches_bip39_crate() {
    let p = Phrase::parse(ABANDON_ART).unwrap();
    let m = bip39::Mnemonic::parse_in_normalized(bip39::Language::English, ABANDON_ART).unwrap();
    assert_eq!(*p.seed().0, m.to_seed_normalized(""));
}

#[test]
fn phrase_normalizes_ascii_whitespace() {
    let messy = format!("  {}\t\n", ABANDON_ART.replace(' ', "  \t"));
    assert_eq!(Phrase::parse(&messy).unwrap().as_str(), ABANDON_ART);
}

#[test]
fn phrase_rejects_wrong_checksum() {
    let bad = ABANDON_ART.replace(" art", " able");
    assert_eq!(Phrase::parse(&bad).unwrap_err(), Error::Phrase("checksum"));
}

#[test]
fn phrase_rejects_twelve_words() {
    let twelve = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    assert_eq!(
        Phrase::parse(twelve).unwrap_err(),
        Error::Phrase("word count")
    );
}

#[test]
fn phrase_rejects_upper_case_and_unknown_words() {
    let upper = ABANDON_ART.replacen("abandon", "Abandon", 1);
    assert_eq!(
        Phrase::parse(&upper).unwrap_err(),
        Error::Phrase("unknown word")
    );
    let unknown = ABANDON_ART.replacen("abandon", "kestrel", 1);
    assert_eq!(
        Phrase::parse(&unknown).unwrap_err(),
        Error::Phrase("unknown word")
    );
}

#[test]
fn phrase_rejects_non_ascii() {
    let nbsp = ABANDON_ART.replacen(' ', "\u{a0}", 1);
    assert_eq!(
        Phrase::parse(&nbsp).unwrap_err(),
        Error::Phrase("non-ASCII")
    );
    let accented = ABANDON_ART.replacen("abandon", "abandón", 1);
    assert_eq!(
        Phrase::parse(&accented).unwrap_err(),
        Error::Phrase("non-ASCII")
    );
}

#[test]
fn info_layout() {
    let i = info(Network::Testnet, Purpose::AccountSpending, 0x0102_0304);
    let mut e = b"KESTREL-KEY".to_vec();
    e.extend_from_slice(&[0x01, 0x01, 0x01, 0x00, 0x01, 0x01, 0x02, 0x03, 0x04]);
    assert_eq!(i.as_slice(), e.as_slice());
    let r = info(Network::Testnet, Purpose::AccountRecovery, 0);
    assert_eq!(&r[11..], &[0x01, 0x01, 0x02, 0x01, 0x01, 0, 0, 0, 0]);
    let a = info(Network::Testnet, Purpose::ValidatorAuthority, 0);
    assert_eq!(&a[11..], &[0x01, 0x01, 0x03, 0x01, 0x01, 0, 0, 0, 0]);
}

#[test]
fn spending_key_is_hkdf_output() {
    let seed = Phrase::parse(ABANDON_ART).unwrap().seed();
    let hk = hkdf::Hkdf::<sha2::Sha256>::new(Some(b"KESTREL-KDF"), &*seed.0);
    let mut okm = [0u8; 64];
    hk.expand(
        &info(Network::Testnet, Purpose::AccountSpending, 0),
        &mut okm,
    )
    .unwrap();
    assert_eq!(
        *account_spending_key(&seed, Network::Testnet, 0)
            .unwrap()
            .to_bytes(),
        okm
    );
}

#[test]
fn debug_is_redacted() {
    let p = Phrase::parse(ABANDON_ART).unwrap();
    assert_eq!(format!("{p:?}"), "Phrase([redacted])");
    assert_eq!(format!("{:?}", p.seed()), "MasterSeed([redacted])");
}

/// Restore vectors: an account phrase and an authority phrase, indices 0 and 1.
fn kdf_json() -> Value {
    let phrases = [
        ("account", ABANDON_ART.to_string()),
        (
            "authority",
            Phrase::from_entropy(&[0x7f; 32])
                .unwrap()
                .as_str()
                .to_string(),
        ),
    ];
    let mut entries = Vec::new();
    for (kind, text) in phrases {
        let seed = Phrase::parse(&text).unwrap().seed();
        let mut keys = Vec::new();
        for index in [0u32, 1] {
            if kind == "account" {
                let s = account_spending_key(&seed, Network::Testnet, index).unwrap();
                let r = account_recovery_key(&seed, Network::Testnet, index).unwrap();
                keys.push(json!({"purpose": "account-spending", "index": index, "private_key": hex(&*s.to_bytes()), "public_key": hex(s.public_key().as_bytes())}));
                keys.push(json!({"purpose": "account-recovery", "index": index, "public_key": hex(&r.public_key().as_bytes())}));
            } else {
                let a = validator_authority_key(&seed, Network::Testnet, index).unwrap();
                keys.push(json!({"purpose": "validator-authority", "index": index, "public_key": hex(&a.public_key().as_bytes())}));
            }
        }
        entries.push(
            json!({"phrase": text, "seed": hex(&*seed.0), "network": "testnet", "keys": keys}),
        );
    }
    json!({"source": "Kestrel crypto spec K1–K3: phrase → seed → keys, testnet", "entries": entries})
}

#[test]
fn kdf_vectors() {
    assert_eq!(
        load("kdf.json"),
        kdf_json(),
        "vectors drifted from the code"
    );
}

#[test]
#[ignore = "regenerates the published vectors; run only with a spec change"]
fn regenerate_vectors() {
    store("kdf.json", &kdf_json());
}
