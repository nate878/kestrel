//! Wallet keys at rest (decision 0054 D-5; crypto K5).

use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use commonware_storage::metadata::{Config, Metadata};
use commonware_utils::sequence::{FixedBytes, U64};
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
        let address = Keys::create(ctx.child("create"), Some("pass"), &phrase, None)
            .await
            .unwrap();
        assert_eq!(address.encode(), vector_address(0));
        let keys = Keys::open(ctx.child("open"), Some("pass")).await.unwrap();
        assert_eq!(keys.address().unwrap(), address);
    });
}

/// A separate recovery phrase changes the address: the recovery key comes from it.
#[test]
fn separate_recovery_phrase_used() {
    deterministic::Runner::default().start(|ctx| async move {
        let spending = Phrase::parse(ABANDON_ART).unwrap();
        let recovery = Phrase::parse(LEGAL_WINNER).unwrap();
        let address = Keys::create(
            ctx.child("create"),
            Some("pass"),
            &spending,
            Some(&recovery),
        )
        .await
        .unwrap();
        assert_ne!(address.encode(), vector_address(0));
        let keys = Keys::open(ctx.child("open"), Some("pass")).await.unwrap();
        assert_eq!(keys.address().unwrap(), address);
    });
}

#[test]
fn wrong_passphrase_refused() {
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        Keys::create(ctx.child("create"), Some("right"), &phrase, None)
            .await
            .unwrap();
        let err = Keys::open(ctx.child("open"), Some("wrong"))
            .await
            .err()
            .unwrap();
        assert!(matches!(err, Error::WrongPassphrase), "{err}");
    });
}

/// A second create never replaces a wallet.
#[test]
fn existing_wallet_kept() {
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        let first = Keys::create(ctx.child("one"), Some("pass"), &phrase, None)
            .await
            .unwrap();
        let other = Phrase::parse(LEGAL_WINNER).unwrap();
        let err = Keys::create(ctx.child("two"), Some("pass"), &other, None)
            .await
            .err()
            .unwrap();
        assert!(matches!(err, Error::Exists), "{err}");
        let keys = Keys::open(ctx.child("open"), Some("pass")).await.unwrap();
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
    if meta.get(&U64::new(ADDRESS)).is_none() {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        let address = Keys {
            spending: phrase.seed(),
            recovery: phrase.seed(),
        }
        .address()
        .unwrap();
        meta.put(U64::new(ADDRESS), address.hash().to_vec());
    }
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
            Keys::create(ctx.child("create"), Some("pass"), &phrase, None)
                .await
                .unwrap();
            let mut record = read_record(ctx.child("read")).await;
            match damage {
                0 => record.truncate(RECORD_LEN - 1),
                1 => record[0] ^= 1,
                2 => record[MAGIC.len()] = 3,
                _ => record[RECORD_LEN - TAG_LEN - 1] ^= 1,
            }
            put_record(ctx.child("tamper"), record).await;
            let err = Keys::open(ctx.child("open"), Some("pass"))
                .await
                .err()
                .unwrap();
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
        let staged = stage(ctx.child("create"), Some("pass"), &phrase, None)
            .await
            .unwrap();
        drop(staged);
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let err = Keys::open(ctx.child("open"), Some("pass"))
            .await
            .err()
            .unwrap();
        assert!(matches!(err, Error::NoWallet), "{err}");
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        Keys::create(ctx.child("again"), Some("pass"), &phrase, None)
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
        let record = seal(&seed, &seed, "pass", &[7; SALT_LEN], 1_000, VERSION).unwrap();
        put_record(ctx.child("weak"), record).await;
        let err = Keys::open(ctx.child("open"), Some("pass"))
            .await
            .err()
            .unwrap();
        assert!(matches!(err, Error::WrongPassphrase), "{err}");
    });
}

/// Nothing about the keys formats them: `Debug` is redacted.
#[test]
fn keys_debug_redacted() {
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        Keys::create(ctx.child("create"), Some("pass"), &phrase, None)
            .await
            .unwrap();
        let keys = Keys::open(ctx.child("open"), Some("pass")).await.unwrap();
        assert_eq!(format!("{keys:?}"), "Keys([redacted])");
    });
}

/// Runs `f` on a tokio runtime whose storage is `dir`, so tests can damage the files.
fn on_disk<F, Fut, T>(dir: &std::path::Path, f: F) -> T
where
    F: FnOnce(commonware_runtime::tokio::Context) -> Fut + Send + 'static,
    Fut: Future<Output = T> + Send,
    T: Send + 'static,
{
    std::fs::create_dir_all(dir).unwrap();
    let config = commonware_runtime::tokio::Config::new().with_storage_directory(dir);
    commonware_runtime::tokio::Runner::new(config).start(f)
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("kestrel-keys-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn create_on_disk(dir: &std::path::Path) {
    on_disk(dir, |ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        Keys::create(ctx, Some("pass"), &phrase, None)
            .await
            .unwrap();
    });
}

fn flip_last_byte(path: &std::path::Path) {
    let mut bytes = std::fs::read(path).unwrap();
    *bytes.last_mut().unwrap() ^= 0xff;
    std::fs::write(path, bytes).unwrap();
}

/// Both Metadata copies hold the record, so one damaged copy (its checksum fails) is recovered
/// from the other, never read as an empty store.
#[test]
fn damaged_copy_recovers_from_other() {
    for copy in 0..2 {
        let dir = scratch(&format!("copy{copy}"));
        create_on_disk(&dir);
        let mut copies: Vec<_> = std::fs::read_dir(dir.join(PARTITION))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        copies.sort();
        assert_eq!(copies.len(), 2);
        flip_last_byte(&copies[copy]);
        let address = on_disk(&dir, |ctx| async move {
            Keys::open(ctx, Some("pass"))
                .await
                .unwrap()
                .address()
                .unwrap()
        });
        assert_eq!(address.encode(), vector_address(0));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Both copies damaged is corruption, and a create refuses rather than replacing the wallet.
#[test]
fn both_copies_damaged_is_corrupt() {
    let dir = scratch("both");
    create_on_disk(&dir);
    for copy in std::fs::read_dir(dir.join(PARTITION)).unwrap() {
        flip_last_byte(&copy.unwrap().path());
    }
    let (open, create) = on_disk(&dir, |ctx| async move {
        let open = Keys::open(ctx.child("open"), Some("pass"))
            .await
            .err()
            .unwrap();
        let phrase = Phrase::parse(LEGAL_WINNER).unwrap();
        let create = Keys::create(ctx.child("create"), Some("pass"), &phrase, None)
            .await
            .err()
            .unwrap();
        (open, create)
    });
    assert!(matches!(open, Error::Corrupt(_)), "{open}");
    assert!(matches!(create, Error::Corrupt(_)), "{create}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A partition holding any key but the one record is corruption for create, exists and open.
#[test]
fn foreign_key_is_corrupt() {
    deterministic::Runner::default().start(|ctx| async move {
        let mut meta = Metadata::<_, U64, Vec<u8>>::init(
            ctx.child("put"),
            Config {
                partition: PARTITION.into(),
                codec_config: ((0..=RECORD_LEN).into(), ()),
            },
        )
        .await
        .unwrap();
        meta.put(U64::new(9), vec![1]);
        drop(meta.sync().await.unwrap());
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        let create = Keys::create(ctx.child("create"), Some("pass"), &phrase, None).await;
        assert!(matches!(create, Err(Error::Corrupt(_))), "{create:?}");
        let exists = Keys::exists(ctx.child("exists")).await;
        assert!(matches!(exists, Err(Error::Corrupt(_))), "{exists:?}");
        let open = Keys::open(ctx.child("open"), Some("pass"))
            .await
            .err()
            .unwrap();
        assert!(matches!(open, Error::Corrupt(_)), "{open}");
    });
}

/// A create that stops after the first of its two syncs has a wallet.
#[test]
fn create_after_one_sync_opens() {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        let (store, _) = stage(ctx.child("create"), Some("pass"), &phrase, None)
            .await
            .unwrap();
        let _ = store.sync().await.unwrap();
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let keys = Keys::open(ctx.child("open"), Some("pass")).await.unwrap();
        assert_eq!(keys.address().unwrap().encode(), vector_address(0));
    });
}

/// The record `create` writes opens under exactly `PASSPHRASE_ITERATIONS`, not one fewer.
#[test]
fn production_record_uses_pinned_count() {
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        Keys::create(ctx.child("create"), Some("pass"), &phrase, None)
            .await
            .unwrap();
        let record = read_record(ctx.child("read")).await;
        let (aad, rest) = record.split_at(AAD_LEN);
        let (body, tag) = rest.split_at(PLAIN_LEN);
        let tag = FixedBytes::<TAG_LEN>::new(tag.try_into().unwrap());
        let salt = &aad[MAGIC.len() + 1..];
        for (count, opens) in [
            (PASSPHRASE_ITERATIONS, true),
            (PASSPHRASE_ITERATIONS - 1, false),
        ] {
            let mut plain = body.to_vec();
            let opened = cipher("pass", salt, count)
                .open(aad, &mut plain, &tag)
                .is_some();
            assert_eq!(opened, opens, "{count}");
        }
    });
}

/// The address is read without the passphrase (key 2, in clear; owner, 2026-12-16), and an
/// address that differs from the one the seeds derive is corruption when the keys are opened.
#[test]
fn address_reads_without_passphrase() {
    deterministic::Runner::default().start(|ctx| async move {
        let err = Keys::address_only(ctx.child("none")).await.err().unwrap();
        assert!(matches!(err, Error::NoWallet), "{err}");
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        let created = Keys::create(ctx.child("create"), Some("pass"), &phrase, None)
            .await
            .unwrap();
        let read = Keys::address_only(ctx.child("read")).await.unwrap();
        assert_eq!(read, created);
        assert_eq!(read.encode(), vector_address(0));
        let mut meta = Metadata::<_, U64, Vec<u8>>::init(
            ctx.child("tamper"),
            Config {
                partition: PARTITION.into(),
                codec_config: ((0..=RECORD_LEN).into(), ()),
            },
        )
        .await
        .unwrap();
        meta.put(U64::new(ADDRESS), vec![7; 32]);
        drop(meta.sync().await.unwrap());
        let open = Keys::open(ctx.child("open"), Some("pass"))
            .await
            .err()
            .unwrap();
        assert!(matches!(open, Error::Corrupt(_)), "{open}");
    });
}

/// A wallet created with no passphrase (owner, 2026-12-16) is version 0x02, sealed under the
/// empty passphrase, in the same owner-only partition: it opens with no passphrase and says it needs none;
/// a sealed wallet says it needs one and does not open without it.
#[test]
fn no_passphrase_wallet_opens_without_one() {
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        Keys::create(ctx.child("create"), None, &phrase, None)
            .await
            .unwrap();
        assert!(!Keys::sealed(ctx.child("sealed")).await.unwrap());
        let record = read_record(ctx.child("read")).await;
        assert_eq!(record.len(), RECORD_LEN);
        assert_eq!(record[MAGIC.len()], VERSION_OPEN);
        // Sealed all the same, under the empty passphrase: no seed byte in the clear.
        let seed = phrase.seed().to_bytes();
        assert!(!record.windows(16).any(|w| w == &seed[..16]));
        let keys = Keys::open(ctx.child("open"), None).await.unwrap();
        assert_eq!(keys.address().unwrap().encode(), vector_address(0));
        let given = Keys::open(ctx.child("given"), Some("pass"))
            .await
            .err()
            .unwrap();
        assert!(matches!(given, Error::WrongPassphrase), "{given}");
    });
    deterministic::Runner::default().start(|ctx| async move {
        let phrase = Phrase::parse(ABANDON_ART).unwrap();
        Keys::create(ctx.child("create"), Some("pass"), &phrase, None)
            .await
            .unwrap();
        assert!(Keys::sealed(ctx.child("sealed")).await.unwrap());
        let none = Keys::open(ctx.child("open"), None).await.err().unwrap();
        assert!(matches!(none, Error::WrongPassphrase), "{none}");
    });
}
