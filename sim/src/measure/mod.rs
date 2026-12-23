//! S4's measurements (storage spec, Measurements S4 reports; decision 0030). They are ignored
//! tests, run by hand on the benchmark machine and never in CI or the nightly run; their tables
//! go to wallet-trust's Sizes table and the storage spec's Limits table. They run on CW's tokio
//! runtime over real files, in a fresh directory under `std::env::temp_dir()` (`TMPDIR` picks
//! the drive), since the deterministic runtime keeps its "disk" on the heap.

mod certify;
mod flush;
pub(crate) mod million;
mod receipt;
mod state;
mod t1;
mod writer;

use std::path::PathBuf;

use commonware_cryptography::{Hasher as _, Sha256};
use commonware_parallel::Sequential;
use commonware_runtime::{Supervisor as _, tokio};
use commonware_storage::translator::EightCap;
use kestrel_execution::state::{Changes, Key, Layout, Record, State, record_key};

/// The state type every measurement builds.
pub type MeasuredState = State<tokio::Context, EightCap, Sequential>;

/// The provisional records (storage spec, QMDB instance): a balance leaf under the account
/// hash, and a key record under a second key.
pub const BALANCE: usize = 32;
pub const KEY_RECORD: usize = 1_408;

/// Accounts staged per batch while building: the build is not a block, so its batches are as
/// large as keeps the staged values (about 14 MB) small beside the state.
const BUILD_BATCH: u64 = 10_000;

/// The two record shapes S4 reports proof sizes for (storage spec, QMDB instance).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Each account holds a balance leaf and, under a second key, its key record: two
    /// records, the most operations a state of that many accounts holds.
    Apart,
    /// Each account holds one record: its balance and keys together.
    InLeaf,
}

impl Shape {
    pub fn name(self) -> &'static str {
        match self {
            Self::Apart => "keys stored apart",
            Self::InLeaf => "keys in the leaf",
        }
    }
}

fn hashed(label: &str, i: u64) -> Key {
    Key::new(Sha256::hash(&[label.as_bytes(), &i.to_be_bytes()]).0)
}

/// Account `i`'s hash.
pub fn account(i: u64) -> Key {
    hashed("account", i)
}

/// Account `i`'s balance-leaf key (or its only record's key, in the leaf shape; execution
/// spec A2).
pub fn leaf(i: u64) -> Key {
    record_key(Record::Balance, &account(i))
}

/// Account `i`'s key-record key (keys stored apart).
pub fn key_record(i: u64) -> Key {
    record_key(Record::Keys, &account(i))
}

/// The hash of an account that holds nothing.
pub fn absent(i: u64) -> Key {
    hashed("absent", i)
}

/// `len` bytes that do not repeat, so no layer below could shrink them.
fn filler(i: u64, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut block = 0u64;
    while out.len() < len {
        let digest = Sha256::hash(&[&i.to_be_bytes()[..], &block.to_be_bytes()]);
        out.extend_from_slice(&digest.0);
        block += 1;
    }
    out.truncate(len);
    out
}

/// The records of accounts `range` in `shape`.
pub fn records(shape: Shape, range: std::ops::Range<u64>) -> Changes {
    let mut changes = Changes::new();
    for i in range {
        match shape {
            Shape::Apart => {
                changes.insert(leaf(i), Some(filler(i, BALANCE)));
                changes.insert(key_record(i), Some(filler(i, KEY_RECORD)));
            }
            Shape::InLeaf => {
                changes.insert(leaf(i), Some(filler(i, BALANCE + KEY_RECORD)));
            }
        }
    }
    changes
}

pub fn layout(prefix: &str) -> Layout<EightCap, Sequential> {
    Layout {
        prefix: prefix.into(),
        translator: EightCap,
        strategy: Sequential,
    }
}

/// A state of `accounts` accounts in `shape`: genesis holds the first batch, and each later
/// batch is staged and applied like a block.
pub async fn build(
    ctx: &tokio::Context,
    prefix: &str,
    shape: Shape,
    accounts: u64,
) -> MeasuredState {
    let first = BUILD_BATCH.min(accounts);
    let mut state = MeasuredState::create(
        ctx.child("state"),
        &layout(prefix),
        &records(shape, 0..first),
    )
    .await
    .expect("create the state");
    let mut start = first;
    while start < accounts {
        let end = (start + BUILD_BATCH).min(accounts);
        let batch = state
            .stage(None, &records(shape, start..end))
            .await
            .expect("stage");
        state = state.apply(batch).await.expect("apply");
        start = end;
    }
    state
}

/// A data directory for one measurement, created new and removed even on a panic.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(case: &str) -> Self {
        let pid = std::process::id();
        for n in 0.. {
            let path = std::env::temp_dir().join(format!("kestrel-measure-{pid}-{case}-{n}"));
            match std::fs::create_dir(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                created => created.expect("create a measurement directory"),
            }
            return Self(path);
        }
        unreachable!("no free directory name")
    }

    /// CW's tokio runtime with its storage in this directory.
    pub fn runner(&self) -> tokio::Runner {
        tokio::Runner::new(tokio::Config::new().with_storage_directory(self.0.clone()))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The HeaderV1 fields the measurements set; the rest are fixed filler.
#[derive(Default)]
pub struct Fields {
    pub height: u64,
    pub epoch: u64,
    pub receipts_root: [u8; 32],
    pub history_root: [u8; 32],
    /// The state root, or filler if `None`.
    pub state_root: Option<[u8; 32]>,
    pub next_committee: [u8; 32],
}

/// A HeaderV1 of the 249-byte fixed part (wallet-trust, Header fields), on the sim's chain.
pub fn header(fields: &Fields) -> Vec<u8> {
    let filler = |label: &str| Sha256::hash(&[label.as_bytes(), &fields.height.to_be_bytes()]).0;
    let mut out = vec![0x01];
    out.extend_from_slice(&crate::committee::CHAIN.0);
    out.extend_from_slice(&fields.height.to_be_bytes());
    out.extend_from_slice(&fields.epoch.to_be_bytes());
    out.extend_from_slice(&(1_800_000_000_000 + fields.height * 250).to_be_bytes());
    out.extend_from_slice(&filler("parent"));
    out.extend_from_slice(&filler("tx"));
    out.extend_from_slice(&fields.receipts_root);
    out.extend_from_slice(&fields.state_root.unwrap_or_else(|| filler("state")));
    out.extend_from_slice(&fields.history_root);
    out.extend_from_slice(&fields.next_committee);
    assert_eq!(out.len(), kestrel_protocol::header::HEADER_PREFIX);
    out
}
