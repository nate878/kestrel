//! Wallet storage and its one commit point (wallet-trust W1–W3), with X1's chain refusal and
//! the devnet's reset (X1d).
//!
//! One CW `Metadata` partition, `wallet-trust`, and content-addressed object files in a
//! directory of their own. A devnet wallet has no network state (key 1; X1c).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use commonware_storage::metadata::{Config, Error as MetaError, Metadata};
use commonware_utils::sequence::U64;
use kestrel_protocol::header::HeaderM1;

use crate::anchor::{Anchor, Pins};

pub const PARTITION: &str = "wallet-trust";
/// Key 2: the chain state of the pinned `chain_id`. Key 3: the object index.
const CHAIN: u64 = 2;
const INDEX: u64 = 3;
const CHAIN_LEN: usize = 32 * 5 + 8 + 1 + 1 + 16;
const ENTRY_LEN: usize = 1 + 32 + 32;
/// At most this many committed objects, so the index stays within one bounded value.
pub const OBJECTS_MAX: usize = 4_096;
const VALUE_MAX: usize = 4 + OBJECTS_MAX * ENTRY_LEN;

/// What an object is (W1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// An anchor bundle: its header and finalization.
    Anchor = 1,
    /// A saved proof (H2).
    Proof = 2,
}

/// One change, committed whole by [`WalletStore::commit`] (W2).
#[derive(Default)]
pub struct Change {
    /// A newly accepted anchor (E4) and the finalization that proved it.
    pub anchor: Option<(Anchor, Vec<u8>)>,
    /// The latest verified balance: its header's height and the value (H5).
    pub balance: Option<(u64, u64)>,
    /// Objects to add, by kind.
    pub objects: Vec<(Kind, Vec<u8>)>,
}

/// How [`WalletStore::open`] found the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    /// No chain state yet: the genesis anchor, committed.
    Fresh,
    /// The stored chain state, recovered (W3).
    Resumed,
    /// Another chain was stored: replaced, keeping nothing of it (X1d), and committed.
    Reset,
}

#[derive(Debug)]
pub enum Error {
    /// Damaged storage: the wallet stops, naming what (W3).
    Corrupt {
        what: String,
    },
    Io {
        op: String,
        source: std::io::Error,
    },
    Metadata {
        op: &'static str,
        source: MetaError,
    },
    /// More than [`OBJECTS_MAX`] objects.
    Full,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Corrupt { what } => write!(f, "the wallet's storage is damaged: {what}"),
            Self::Io { op, source } => write!(f, "cannot {op}: {source}"),
            Self::Metadata { op, source } => write!(f, "cannot {op}: {source}"),
            Self::Full => write!(f, "the wallet holds {OBJECTS_MAX} objects, its limit"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ChainState {
    chain_id: [u8; 32],
    anchor: Digest,
    /// The anchor bundle's object name; zero for the genesis anchor.
    bundle: Digest,
    balance: Option<(u64, u64)>,
}

pub struct WalletStore<E: commonware_storage::Context> {
    meta: Option<Metadata<E, U64, Vec<u8>>>,
    objects: PathBuf,
    chain: ChainState,
    anchor: Anchor,
    index: Vec<(Kind, Digest)>,
}

fn io(op: impl Into<String>) -> impl FnOnce(std::io::Error) -> Error {
    let op = op.into();
    move |source| Error::Io { op, source }
}

fn corrupt(what: impl Into<String>) -> Error {
    Error::Corrupt { what: what.into() }
}

impl<E: commonware_storage::Context> WalletStore<E> {
    /// Opens the store for `pins`' chain (W3), with objects in `objects`. A store of another
    /// chain is replaced by this one's genesis state, the old objects dropped from the index in
    /// the same commit and then deleted (X1d). Both Metadata copies invalid, an indexed object
    /// missing or not hashing to its name, or an undecodable value is corruption.
    pub async fn open(context: E, objects: &Path, pins: &Pins) -> Result<(Self, Opened), Error> {
        let config = Config {
            partition: PARTITION.into(),
            codec_config: ((0..=VALUE_MAX).into(), ()),
        };
        let meta = Metadata::<E, U64, Vec<u8>>::init(context, config)
            .await
            .map_err(|source| match source {
                MetaError::Corruption(detail) => corrupt(format!("{PARTITION}: {detail}")),
                source => Error::Metadata {
                    op: "open the wallet's storage",
                    source,
                },
            })?;
        create_durably(objects)?;
        if meta.get(&U64::new(CHAIN)).is_some() != meta.get(&U64::new(INDEX)).is_some() {
            return Err(corrupt(
                "the chain state and the object index are not both present",
            ));
        }
        let stored = meta
            .get(&U64::new(CHAIN))
            .map(|v| decode_chain(v))
            .transpose()?;
        let index = meta
            .get(&U64::new(INDEX))
            .map(|v| decode_index(v))
            .transpose()?
            .unwrap_or_default();
        let genesis = Anchor::genesis(pins);
        let fresh = ChainState {
            chain_id: pins.chain_id().0,
            anchor: genesis.digest,
            bundle: Digest::from([0; 32]),
            balance: None,
        };
        let mut store = Self {
            meta: Some(meta),
            objects: objects.to_path_buf(),
            chain: fresh,
            anchor: genesis,
            index: Vec::new(),
        };
        let opened = match stored {
            Some(chain) if chain.chain_id == pins.chain_id().0 => {
                store.index = index;
                store.verify_objects()?;
                store.chain = chain;
                store.anchor = store.load_anchor(pins)?;
                Opened::Resumed
            }
            stored => {
                let (chain, index) = (store.chain, Vec::new());
                store.write_state(&chain, &index).await?;
                if stored.is_some() {
                    Opened::Reset
                } else {
                    Opened::Fresh
                }
            }
        };
        store.delete_unindexed()?;
        Ok((store, opened))
    }

    pub fn anchor(&self) -> &Anchor {
        &self.anchor
    }

    pub fn balance(&self) -> Option<(u64, u64)> {
        self.chain.balance
    }

    /// The committed objects of `kind`, each read and checked against its name.
    pub fn objects(&self, kind: Kind) -> Result<Vec<Vec<u8>>, Error> {
        self.index
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, d)| self.read(d))
            .collect()
    }

    /// W2: each new object is written to a temporary file, synced, renamed to its digest and
    /// its directory synced; then the Metadata keys; then the Metadata sync, the one commit
    /// point. Nothing the change holds is visible before it returns.
    pub async fn commit(&mut self, change: Change) -> Result<(), Error> {
        let mut index = self.index.clone();
        let mut chain = self.chain;
        for (kind, bytes) in &change.objects {
            let name = self.write_object(bytes)?;
            index.push((*kind, name));
        }
        if let Some((anchor, finalization)) = &change.anchor {
            let mut bundle = (anchor.header.encode().len() as u32).to_be_bytes().to_vec();
            bundle.extend_from_slice(&anchor.header.encode());
            bundle.extend_from_slice(finalization);
            let name = self.write_object(&bundle)?;
            index.push((Kind::Anchor, name));
            chain.anchor = anchor.digest;
            chain.bundle = name;
        }
        if let Some(balance) = change.balance {
            chain.balance = Some(balance);
        }
        index.sort();
        index.dedup();
        if index.len() > OBJECTS_MAX {
            return Err(Error::Full);
        }
        // Published only once the sync returns: a failed or cancelled commit leaves the store as
        // it was (a cancelled one also leaves it refusing further commits; `write_state`).
        self.write_state(&chain, &index).await?;
        (self.chain, self.index) = (chain, index);
        if let Some((anchor, _)) = change.anchor {
            self.anchor = anchor;
        }
        Ok(())
    }

    async fn write_state(
        &mut self,
        chain: &ChainState,
        index: &[(Kind, Digest)],
    ) -> Result<(), Error> {
        let mut meta = self
            .meta
            .take()
            .ok_or_else(|| corrupt("an earlier sync failed"))?;
        meta.put(U64::new(CHAIN), encode_chain(chain));
        meta.put(U64::new(INDEX), encode_index(index));
        let meta = meta.sync().await.map_err(|source| Error::Metadata {
            op: "commit the wallet's storage",
            source,
        })?;
        self.meta = Some(meta);
        Ok(())
    }

    fn path(&self, name: &Digest) -> PathBuf {
        self.objects.join(hex(&name.0))
    }

    fn write_object(&self, bytes: &[u8]) -> Result<Digest, Error> {
        let name = Sha256::hash(&[bytes]);
        let path = self.path(&name);
        let temp = self.objects.join(format!("{}.tmp", hex(&name.0)));
        let mut file =
            std::fs::File::create(&temp).map_err(io(format!("create {}", temp.display())))?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(io(format!("write {}", temp.display())))?;
        std::fs::rename(&temp, &path).map_err(io(format!("rename {}", temp.display())))?;
        std::fs::File::open(&self.objects)
            .and_then(|d| d.sync_all())
            .map_err(io(format!("sync {}", self.objects.display())))?;
        Ok(name)
    }

    fn read(&self, name: &Digest) -> Result<Vec<u8>, Error> {
        let path = self.path(name);
        let bytes =
            std::fs::read(&path).map_err(|e| corrupt(format!("{}: {e}", path.display())))?;
        if Sha256::hash(&[&bytes]) != *name {
            return Err(corrupt(format!(
                "{} does not hash to its name",
                path.display()
            )));
        }
        Ok(bytes)
    }

    fn verify_objects(&self) -> Result<(), Error> {
        self.index
            .iter()
            .try_for_each(|(_, d)| self.read(d).map(drop))
    }

    /// The committed anchor: the genesis one, or its bundle's header, whose digest must be the
    /// stored one.
    fn load_anchor(&self, pins: &Pins) -> Result<Anchor, Error> {
        if self.chain.bundle == Digest::from([0; 32]) {
            let genesis = Anchor::genesis(pins);
            return (genesis.digest == self.chain.anchor)
                .then_some(genesis)
                .ok_or_else(|| corrupt("the anchor is not the genesis"));
        }
        if !self.index.contains(&(Kind::Anchor, self.chain.bundle)) {
            return Err(corrupt("the anchor's bundle is not indexed"));
        }
        let bundle = self.read(&self.chain.bundle)?;
        let header = bundle
            .get(..4)
            .and_then(|l| bundle.get(4..4 + u32::from_be_bytes([l[0], l[1], l[2], l[3]]) as usize))
            .ok_or_else(|| corrupt("the anchor's bundle is truncated"))?;
        let header =
            HeaderM1::decode(header).map_err(|e| corrupt(format!("the anchor's header: {e:?}")))?;
        if header.digest() != self.chain.anchor {
            return Err(corrupt("the anchor's bundle is not the anchor"));
        }
        Ok(Anchor {
            header,
            digest: self.chain.anchor,
        })
    }

    /// W3: files that are not committed objects were never committed (or belong to a chain
    /// replaced under X1d), and are deleted.
    fn delete_unindexed(&self) -> Result<(), Error> {
        let names: std::collections::BTreeSet<String> =
            self.index.iter().map(|(_, d)| hex(&d.0)).collect();
        let entries = std::fs::read_dir(&self.objects)
            .map_err(io(format!("list {}", self.objects.display())))?;
        for entry in entries {
            let entry = entry.map_err(io(format!("list {}", self.objects.display())))?;
            let name = entry.file_name();
            if !name.to_str().is_some_and(|n| names.contains(n)) {
                std::fs::remove_file(entry.path())
                    .map_err(io(format!("remove {}", entry.path().display())))?;
            }
        }
        Ok(())
    }
}

/// Creates `dir` and any missing parents, syncing each new entry's parent, so a committed
/// index never names files in a directory a power cut could lose (W2 step 1).
fn create_durably(dir: &Path) -> Result<(), Error> {
    if dir.is_dir() {
        return Ok(());
    }
    if let Some(parent) = dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        create_durably(parent)?;
    }
    std::fs::create_dir(dir).map_err(io(format!("create {}", dir.display())))?;
    let parent = dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::File::open(parent)
        .and_then(|d| d.sync_all())
        .map_err(io(format!("sync {}", parent.display())))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn encode_chain(c: &ChainState) -> Vec<u8> {
    let mut v = Vec::with_capacity(CHAIN_LEN);
    v.extend_from_slice(&c.chain_id);
    v.extend_from_slice(&c.anchor.0);
    // K's digest, k, origin and the suspended flag: under M2's one committee, always the
    // genesis record's hash slot (zero here, as the anchor fixes it), 0, zero and 0.
    v.extend_from_slice(&[0; 32]);
    v.extend_from_slice(&0u64.to_be_bytes());
    v.extend_from_slice(&[0; 32]);
    v.push(0);
    v.extend_from_slice(&c.bundle.0);
    let (flag, (h, b)) = c.balance.map_or((0, (0, 0)), |b| (1, b));
    v.push(flag);
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&b.to_be_bytes());
    v
}

fn decode_chain(v: &[u8]) -> Result<ChainState, Error> {
    let bad = || corrupt("the chain state does not decode");
    if v.len() != CHAIN_LEN {
        return Err(bad());
    }
    let d = |at: usize| Digest::from(<[u8; 32]>::try_from(&v[at..at + 32]).unwrap_or([0; 32]));
    let u = |at: usize| u64::from_be_bytes(<[u8; 8]>::try_from(&v[at..at + 8]).unwrap_or([0; 8]));
    if v[64..136].iter().any(|&b| b != 0) || v[136] != 0 {
        return Err(bad());
    }
    let balance = match v[169] {
        0 if v[170..].iter().all(|&b| b == 0) => None,
        1 => Some((u(170), u(178))),
        _ => return Err(bad()),
    };
    Ok(ChainState {
        chain_id: d(0).0,
        anchor: d(32),
        bundle: d(137),
        balance,
    })
}

fn encode_index(index: &[(Kind, Digest)]) -> Vec<u8> {
    let mut v = (index.len() as u32).to_be_bytes().to_vec();
    for (kind, d) in index {
        v.push(*kind as u8);
        v.extend_from_slice(&d.0);
        v.extend_from_slice(&[0; 32]);
    }
    v
}

fn decode_index(v: &[u8]) -> Result<Vec<(Kind, Digest)>, Error> {
    let bad = || corrupt("the object index does not decode");
    let n = v
        .get(..4)
        .map(|n| u32::from_be_bytes([n[0], n[1], n[2], n[3]]) as usize)
        .ok_or_else(bad)?;
    if n > OBJECTS_MAX || v.len() != 4 + n * ENTRY_LEN {
        return Err(bad());
    }
    v[4..]
        .as_chunks::<ENTRY_LEN>()
        .0
        .iter()
        .map(|e| {
            let kind = match e[0] {
                1 => Kind::Anchor,
                2 => Kind::Proof,
                _ => return Err(bad()),
            };
            if e[33..].iter().any(|&b| b != 0) {
                return Err(bad());
            }
            Ok((
                kind,
                Digest::from(<[u8; 32]>::try_from(&e[1..33]).map_err(|_| bad())?),
            ))
        })
        .collect::<Result<Vec<_>, Error>>()
        .and_then(|index| {
            // Canonical: strictly ascending, as `commit` writes it.
            index
                .windows(2)
                .all(|w| w[0] < w[1])
                .then_some(index)
                .ok_or_else(bad)
        })
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
