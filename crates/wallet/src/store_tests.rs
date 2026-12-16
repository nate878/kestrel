//! Wallet-trust W2, W3, X1 and X1c–X1d on a real runtime's storage.

use std::path::PathBuf;

use commonware_runtime::{Runner as _, Supervisor as _, tokio};

use super::*;
use crate::anchor::Pins;
use crate::anchor::tests::chain;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kestrel-wallet-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Runs `f` on a tokio runtime whose storage is `dir`, which exists before the runtime starts
/// (CW syncs it at startup).
fn run<F, Fut, T>(dir: &std::path::Path, f: F) -> T
where
    F: FnOnce(tokio::Context) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = T> + Send,
    T: Send + 'static,
{
    std::fs::create_dir_all(dir).unwrap();
    let config = tokio::Config::new().with_storage_directory(dir);
    tokio::Runner::new(config).start(f)
}

fn open(dir: &std::path::Path, pins: &Pins) -> Result<Opened, String> {
    let pins = pins.clone();
    run(dir, move |c| async move {
        WalletStore::open(c, &pins)
            .await
            .map(|(_, opened)| opened)
            .map_err(|e| e.to_string())
    })
}

/// Commits an advanced anchor, a balance and one saved proof.
fn fill(dir: &std::path::Path, seed: u8) -> Anchor {
    let c = chain(seed);
    let h = c.header(7, 5_000, 1);
    let (header, f) = c.evidence(&h);
    let pins = c.pins.clone();
    run(dir, move |ctx| async move {
        let (store, _) = WalletStore::open(ctx, &pins).await.unwrap();
        let next = store.anchor().accept(&pins, &header, &f).unwrap().unwrap();
        let change = Change {
            anchor: Some((next, f)),
            balance: Some((7, 42)),
            objects: vec![(Kind::Proof, b"proof".to_vec())],
        };
        store.commit(change).await.unwrap();
        next
    })
}

#[test]
fn commit_then_resume() {
    let dir = scratch("resume");
    let c = chain(0);
    assert_eq!(open(&dir, &c.pins), Ok(Opened::Fresh));
    let next = fill(&dir, 0);
    let pins = c.pins.clone();
    let (anchor, balance, proofs) = run(&dir, move |ctx| async move {
        let (store, opened) = WalletStore::open(ctx, &pins).await.unwrap();
        assert_eq!(opened, Opened::Resumed);
        (
            *store.anchor(),
            store.balance(),
            store.objects(Kind::Proof).await.unwrap(),
        )
    });
    assert_eq!(anchor, next);
    assert_eq!(balance, Some((7, 42)));
    assert_eq!(proofs, vec![b"proof".to_vec()]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// X1d: a re-initialised devnet at the same path is a new chain: its state starts at genesis,
/// and nothing of the old chain is shown or kept.
#[test]
fn new_chain_starts_fresh_history() {
    let dir = scratch("reset");
    fill(&dir, 0);
    let next = chain(0x55);
    let pins = next.pins.clone();
    let (opened, anchor, balance, proofs) = run(&dir, move |ctx| async move {
        let (store, opened) = WalletStore::open(ctx, &pins).await.unwrap();
        (
            opened,
            *store.anchor(),
            store.balance(),
            store.objects(Kind::Proof).await.unwrap(),
        )
    });
    assert_eq!(opened, Opened::Reset);
    assert_eq!(anchor, Anchor::genesis(&next.pins));
    assert_eq!((balance, proofs.len()), (None, 0));
    // The reset was committed: the next open resumes the new chain.
    assert_eq!(open(&dir, &next.pins), Ok(Opened::Resumed));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn reset_starts_fresh_chain_state() {
    new_chain_starts_fresh_history();
}

/// X1c: a devnet wallet writes no network state (key 1).
#[test]
fn devnet_starts_without_network_state() {
    let dir = scratch("nonet");
    let pins = chain(0).pins;
    let keys = run(&dir, move |ctx| async move {
        let (store, _) = WalletStore::open(ctx, &pins).await.unwrap();
        store
            .meta
            .keys()
            .map(|k| u64::from_be_bytes(k.as_ref().try_into().unwrap()))
            .collect::<Vec<_>>()
    });
    assert_eq!(keys, vec![CHAIN, INDEX]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The journal's data blobs, newest last.
fn object_blobs(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut blobs: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let name = p.file_name().unwrap().to_str().unwrap();
            name == format!("{OBJECTS}_data")
        })
        .flat_map(|p| std::fs::read_dir(p).unwrap().map(|e| e.unwrap().path()))
        .collect();
    blobs.sort();
    blobs
}

/// W3: a committed object lost or damaged stops the wallet, naming the objects.
#[test]
fn damaged_object_is_corrupt() {
    for damage in ["truncate", "tamper"] {
        let dir = scratch(damage);
        fill(&dir, 0);
        let blob = object_blobs(&dir).pop().unwrap();
        let mut bytes = std::fs::read(&blob).unwrap();
        if damage == "truncate" {
            bytes.truncate(bytes.len() / 2);
        } else {
            let at = bytes.len() / 2;
            bytes[at] ^= 0xff;
        }
        std::fs::write(&blob, bytes).unwrap();
        let err = open(&dir, &chain(0).pins).unwrap_err();
        assert!(
            err.contains("damaged") && err.contains(OBJECTS),
            "{damage}: {err}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// W3: structural damage CW reports in its own terms (a damaged blob header, a missing data
/// blob, damaged offsets) is `Error::Corrupt`, never an I/O error or a shorter store.
#[test]
fn structural_damage_is_corrupt() {
    for damage in ["header", "missing", "offsets"] {
        let dir = scratch(damage);
        fill(&dir, 0);
        let data = object_blobs(&dir).pop().unwrap();
        match damage {
            "header" => {
                let mut bytes = std::fs::read(&data).unwrap();
                bytes[0] ^= 0xff;
                std::fs::write(&data, bytes).unwrap();
            }
            "missing" => std::fs::remove_file(&data).unwrap(),
            _ => {
                let offsets = dir.join(format!("{OBJECTS}_offsets-blobs"));
                for blob in std::fs::read_dir(offsets).unwrap() {
                    std::fs::write(blob.unwrap().path(), b"").unwrap();
                }
            }
        }
        let pins = chain(0).pins;
        let err = run(&dir, move |ctx| async move {
            WalletStore::open(ctx, &pins).await.err().unwrap()
        });
        assert!(matches!(err, Error::Corrupt { .. }), "{damage}: {err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// W2/W3: objects appended and synced but never committed (a stop before the Metadata sync)
/// are discarded at the next open, and the committed state is unchanged.
#[test]
fn uncommitted_object_discarded() {
    let dir = scratch("uncommitted");
    fill(&dir, 0);
    let pins = chain(0).pins;
    let p = pins.clone();
    run(&dir, move |ctx| async move {
        let (store, _) = WalletStore::open(ctx, &p).await.unwrap();
        let (journal, _) = store.journal.append(&b"stray".to_vec()).await.unwrap();
        journal.sync().await.unwrap();
    });
    let (opened, anchor, balance, proofs) = run(&dir, move |ctx| async move {
        let (store, opened) = WalletStore::open(ctx, &pins).await.unwrap();
        let proofs = store.objects(Kind::Proof).await.unwrap();
        (opened, *store.anchor(), store.balance(), proofs)
    });
    assert_eq!(opened, Opened::Resumed);
    assert_eq!(anchor.header.height, 7);
    assert_eq!((balance, proofs), (Some((7, 42)), vec![b"proof".to_vec()]));
    // The discard is durable: the journal opened without a cap ends at the committed count.
    let end = run(&dir, |ctx| async move {
        Objects::<_>::init(ctx.child("objects"), objects_config())
            .await
            .unwrap()
            .bounds()
    });
    assert_eq!(end, 0..2);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// X1d: the reset leaves none of the old chain's objects in the journal.
#[test]
fn reset_discards_old_objects() {
    let dir = scratch("resetobj");
    fill(&dir, 0);
    let pins = chain(0x55).pins;
    let size = run(&dir, move |ctx| async move {
        let (store, _) = WalletStore::open(ctx, &pins).await.unwrap();
        store.journal.size()
    });
    assert_eq!(size, 0);
    let end = run(&dir, |ctx| async move {
        Objects::<_>::init(ctx.child("objects"), objects_config())
            .await
            .unwrap()
            .bounds()
    });
    assert_eq!(end, 0..0);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// W3: both Metadata copies invalid is corruption (CW's own check), never a fresh start.
#[test]
fn both_copies_corrupt_stops() {
    let dir = scratch("copies");
    fill(&dir, 0);
    let partition = dir.join(PARTITION);
    for copy in std::fs::read_dir(&partition).unwrap() {
        let path = copy.unwrap().path();
        let mut bytes = std::fs::read(&path).unwrap();
        if let Some(b) = bytes.last_mut() {
            *b ^= 0xff;
        }
        std::fs::write(&path, bytes).unwrap();
    }
    let err = open(&dir, &chain(0).pins).unwrap_err();
    assert!(err.contains("damaged"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// W3: a checksum-valid Metadata holding any key but exactly 2 and 3 (or none) is corruption,
/// never a fresh start.
#[test]
fn unexpected_key_is_corrupt() {
    for keys in [vec![7u64], vec![CHAIN, INDEX, 7]] {
        let dir = scratch(&format!("key{}", keys.len()));
        if keys.contains(&CHAIN) {
            fill(&dir, 0);
        }
        run(&dir, move |ctx| async move {
            let config = Config {
                partition: PARTITION.into(),
                codec_config: ((0..=VALUE_MAX).into(), ()),
            };
            let mut meta = Metadata::<_, U64, Vec<u8>>::init(ctx.child("meta"), config)
                .await
                .unwrap();
            for k in keys.iter().filter(|&&k| k == 7) {
                meta.put(U64::new(*k), vec![1]);
            }
            meta.sync().await.unwrap();
        });
        let err = open(&dir, &chain(0).pins).unwrap_err();
        assert!(err.contains("damaged"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// W3: the committed anchor's bundle is checked again, as E4 accepted it, from the genesis
/// anchor: a bundle whose header digest matches but whose finalization is another block's is
/// corruption.
#[test]
fn stored_anchor_rechecked() {
    let dir = scratch("anchor");
    let c = chain(0);
    let h = c.header(7, 5_000, 1);
    let next = Anchor {
        header: h,
        digest: h.digest(),
    };
    let weak = c.finalization(&Digest::from([0xee; 32]), 0, &[0, 1, 2]);
    let pins = c.pins.clone();
    run(&dir, move |ctx| async move {
        let (store, _) = WalletStore::open(ctx, &pins).await.unwrap();
        let change = Change {
            anchor: Some((next, weak)),
            ..Change::default()
        };
        store.commit(change).await.unwrap();
    });
    let err = open(&dir, &c.pins).unwrap_err();
    assert!(err.contains("damaged") && err.contains("anchor"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}
