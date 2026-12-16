//! Wallet keys at rest (decision 0054 D-5; crypto K5).

use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use commonware_storage::metadata::{Config, Metadata};
use commonware_utils::sequence::U64;
use kestrel_crypto::kdf::Phrase;

use super::*;

const ABANDON_ART: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";
/// BIP-39's "legal winner" 24-word reference phrase: a second phrase for the recovery key.
const LEGAL_WINNER: &str = "legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth title";

fn vector_address(index: usize) -> String {
    let v: serde_json::Value =
        serde_json::from_str(include_str!("../../crypto/vectors/addresses.json")).unwrap();
    assert_eq!(v["phrase"], ABANDON_ART);
    v["accounts"][index]["address"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The `kdf.json` account phrase restores to `addresses.json`'s account 0, with the recovery
/// key from the same phrase; reopening gives the same address and spending key.
#[test]
fn restore_matches_kdf_vector() {
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        let address = Keys::create(ctx.child("create"), "pass", &phrase, None)
            .await
            .unwrap();
        assert_eq!(address.encode(), vector_address(0));
        let keys = Keys::open(ctx.child("open"), "pass").await.unwrap();
        assert_eq!(keys.address().unwrap(), address);
    });
}

/// A separate recovery phrase changes the address: the recovery key comes from it.
#[test]
fn separate_recovery_phrase_used() {
    deterministic::Runner::default().start(|ctx| async move {
        let spending = Phrase::parse(ABANDON_ART).unwrap();
        let recovery = Phrase::parse(LEGAL_WINNER).unwrap();
        let address = Keys::create(ctx.child("create"), "pass", &spending, Some(&recovery))
            .await
            .unwrap();
        assert_ne!(address.encode(), vector_address(0));
        let keys = Keys::open(ctx.child("open"), "pass").await.unwrap();
        assert_eq!(keys.address().unwrap(), address);
    });
}

#[test]
fn wrong_passphrase_refused() {
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        Keys::create(ctx.child("create"), "right", &phrase, None)
            .await
            .unwrap();
        let err = Keys::open(ctx.child("open"), "wrong").await.err().unwrap();
        assert!(matches!(err, Error::WrongPassphrase), "{err}");
    });
}

/// A second create never replaces a wallet.
#[test]
fn existing_wallet_kept() {
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        let first = Keys::create(ctx.child("one"), "pass", &phrase, None)
            .await
            .unwrap();
        let other = Phrase::parse(LEGAL_WINNER).unwrap();
        let err = Keys::create(ctx.child("two"), "pass", &other, None)
            .await
            .err()
            .unwrap();
        assert!(matches!(err, Error::Exists), "{err}");
        let keys = Keys::open(ctx.child("open"), "pass").await.unwrap();
        assert_eq!(keys.address().unwrap(), first);
    });
}

async fn put_record(ctx: deterministic::Context, record: Vec<u8>) {
    let mut meta = Metadata::<_, U64, Vec<u8>>::init(
        ctx,
        Config {
            partition: PARTITION.into(),
            codec_config: ((0..=RECORD_LEN).into(), ()),
        },
    )
    .await
    .unwrap();
    meta.put(U64::new(RECORD), record);
    meta.sync().await.unwrap();
}

/// A record that is not one this wallet writes (another length, magic or version) is
/// corruption, never a wrong passphrase; a damaged ciphertext cannot be told from a wrong
/// passphrase, and is refused as one.
#[test]
fn tampered_wallet_is_corrupt() {
    for (what, damage) in [
        ("short", 0usize),
        ("magic", 1),
        ("version", 2),
        ("ciphertext", 3),
    ] {
        deterministic::Runner::default().start(move |ctx| async move {
            let phrase = Phrase::parse(ABANDON_ART).unwrap();
            Keys::create(ctx.child("create"), "pass", &phrase, None)
                .await
                .unwrap();
            let mut record = read_record(ctx.child("read")).await;
            match damage {
                0 => record.truncate(RECORD_LEN - 1),
                1 => record[0] ^= 1,
                2 => record[MAGIC.len()] = 2,
                _ => record[RECORD_LEN - TAG_LEN - 1] ^= 1,
            }
            put_record(ctx.child("tamper"), record).await;
            let err = Keys::open(ctx.child("open"), "pass").await.err().unwrap();
            if damage == 3 {
                assert!(matches!(err, Error::WrongPassphrase), "{what}: {err}");
            } else {
                assert!(matches!(err, Error::Corrupt(_)), "{what}: {err}");
            }
        });
    }
}

async fn read_record(ctx: deterministic::Context) -> Vec<u8> {
    let meta = Metadata::<_, U64, Vec<u8>>::init(
        ctx,
        Config {
            partition: PARTITION.into(),
            codec_config: ((0..=RECORD_LEN).into(), ()),
        },
    )
    .await
    .unwrap();
    meta.get(&U64::new(RECORD)).unwrap().clone()
}

/// A create that stops before its Metadata sync leaves no wallet, and a later create works.
#[test]
fn create_interrupted_leaves_no_wallet() {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        let staged = stage(ctx.child("create"), "pass", &phrase, None)
            .await
            .unwrap();
        drop(staged);
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let err = Keys::open(ctx.child("open"), "pass").await.err().unwrap();
        assert!(matches!(err, Error::NoWallet), "{err}");
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        Keys::create(ctx.child("again"), "pass", &phrase, None)
            .await
            .unwrap();
    });
}

/// The owner's floor (decision 0054): 210,000 iterations, never lower. A record sealed with
/// fewer is refused.
#[test]
fn passphrase_iterations_pinned() {
    assert_eq!(PASSPHRASE_ITERATIONS, 210_000);
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        let seed = phrase.seed();
        let record = seal(&seed, &seed, "pass", &[7; SALT_LEN], 1_000).unwrap();
        put_record(ctx.child("weak"), record).await;
        let err = Keys::open(ctx.child("open"), "pass").await.err().unwrap();
        assert!(matches!(err, Error::WrongPassphrase), "{err}");
    });
}

/// Nothing about the keys formats them: `Debug` is redacted.
#[test]
fn keys_debug_redacted() {
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        Keys::create(ctx.child("create"), "pass", &phrase, None)
            .await
            .unwrap();
        let keys = Keys::open(ctx.child("open"), "pass").await.unwrap();
        assert_eq!(format!("{keys:?}"), "Keys([redacted])");
    });
}
