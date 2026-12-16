//! Wallet-trust W2, W3, X1 and X1c–X1d on a real runtime's storage.

use std::path::PathBuf;

use commonware_runtime::{Runner as _, tokio};

use super::*;
use crate::anchor::Pins;
use crate::anchor::tests::chain;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kestrel-wallet-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Runs `f` on a tokio runtime whose storage is `dir/meta`, with objects in `dir/objects`.
fn run<F, Fut, T>(dir: &std::path::Path, f: F) -> T
where
    F: FnOnce(tokio::Context, PathBuf) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = T> + Send,
    T: Send + 'static,
{
    let config = tokio::Config::new().with_storage_directory(dir.join("meta"));
    let objects = dir.join("objects");
    tokio::Runner::new(config).start(move |context| f(context, objects))
}

fn open(dir: &std::path::Path, pins: &Pins) -> Result<Opened, String> {
    let pins = pins.clone();
    run(dir, move |c, o| async move {
        WalletStore::open(c, &o, &pins)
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
    run(dir, move |ctx, o| async move {
        let (mut store, _) = WalletStore::open(ctx, &o, &pins).await.unwrap();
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
    let (anchor, balance, proofs) = run(&dir, move |ctx, o| async move {
        let (store, opened) = WalletStore::open(ctx, &o, &pins).await.unwrap();
        assert_eq!(opened, Opened::Resumed);
        (
            *store.anchor(),
            store.balance(),
            store.objects(Kind::Proof).unwrap(),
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
    let (opened, anchor, balance, proofs) = run(&dir, move |ctx, o| async move {
        let (store, opened) = WalletStore::open(ctx, &o, &pins).await.unwrap();
        (
            opened,
            *store.anchor(),
            store.balance(),
            store.objects(Kind::Proof).unwrap(),
        )
    });
    assert_eq!(opened, Opened::Reset);
    assert_eq!(anchor, Anchor::genesis(&next.pins));
    assert_eq!((balance, proofs.len()), (None, 0));
    assert_eq!(std::fs::read_dir(dir.join("objects")).unwrap().count(), 0);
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
    let keys = run(&dir, move |ctx, o| async move {
        let (store, _) = WalletStore::open(ctx, &o, &pins).await.unwrap();
        store
            .meta
            .as_ref()
            .unwrap()
            .keys()
            .map(|k| u64::from_be_bytes(k.as_ref().try_into().unwrap()))
            .collect::<Vec<_>>()
    });
    assert_eq!(keys, vec![CHAIN, INDEX]);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn object_files(dir: &std::path::Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir.join("objects"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect()
}

/// W3: an indexed object missing, or not hashing to its name, stops the wallet, naming it.
#[test]
fn damaged_object_is_corrupt() {
    for damage in ["delete", "tamper"] {
        let dir = scratch(damage);
        fill(&dir, 0);
        let victim = object_files(&dir).into_iter().next().unwrap();
        if damage == "delete" {
            std::fs::remove_file(&victim).unwrap();
        } else {
            std::fs::write(&victim, b"other").unwrap();
        }
        let err = open(&dir, &chain(0).pins).unwrap_err();
        assert!(
            err.contains("damaged") && err.contains(victim.file_name().unwrap().to_str().unwrap()),
            "{err}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// W2/W3: an object written but never committed (a stop before the Metadata sync) is deleted
/// at the next open, and the committed state is unchanged.
#[test]
fn uncommitted_object_deleted() {
    let dir = scratch("unindexed");
    fill(&dir, 0);
    std::fs::write(dir.join("objects").join("ab".repeat(32)), b"stray").unwrap();
    std::fs::write(dir.join("objects").join("x.tmp"), b"torn").unwrap();
    assert_eq!(open(&dir, &chain(0).pins), Ok(Opened::Resumed));
    assert_eq!(object_files(&dir).len(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// W3: both Metadata copies invalid is corruption (CW's own check), never a fresh start.
#[test]
fn both_copies_corrupt_stops() {
    let dir = scratch("copies");
    fill(&dir, 0);
    let partition = dir.join("meta").join(PARTITION);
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
