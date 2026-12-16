//! Wallet storage and its one commit point (wallet-trust W1–W3), with X1's chain refusal and
//! the devnet's reset (X1d).
//!
//! One CW `Metadata` partition, `wallet-trust`, and one CW contiguous variable journal,
//! `wallet-objects`, holding the committed objects in order. CW owns every file and directory
//! sync. A devnet wallet has no network state (key 1; X1c).

use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use commonware_runtime::buffer::paged::CacheRef;
use commonware_storage::journal::Error as JournalError;
use commonware_storage::journal::contiguous::{Contiguous as _, variable};
use commonware_storage::metadata::{Config, Error as MetaError, Metadata};
use commonware_utils::sequence::U64;
use commonware_utils::{NZU16, NZU64, NZUsize};
use kestrel_protocol::header::HEADER_M1;

use crate::anchor::{Anchor, Pins};
use crate::frame::REPLY_MAX;

pub const PARTITION: &str = "wallet-trust";
pub const OBJECTS: &str = "wallet-objects";
/// Key 2: the chain state of the pinned `chain_id`. Key 3: the object index.
const CHAIN: u64 = 2;
const INDEX: u64 = 3;
const CHAIN_LEN: usize = 32 * 5 + 8 + 1 + 1 + 16;
const ENTRY_LEN: usize = 1 + 32 + 32;
/// At most this many committed objects, so the index stays within one bounded value.
pub const OBJECTS_MAX: usize = 4_096;
/// The largest object: a reply's size (an anchor bundle or a saved proof).
pub const OBJECT_MAX: usize = REPLY_MAX;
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
    Metadata {
        op: &'static str,
        source: MetaError,
    },
    Journal {
        op: &'static str,
        source: JournalError,
    },
    /// More than [`OBJECTS_MAX`] objects, or one over [`OBJECT_MAX`] bytes.
    Full,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Corrupt { what } => write!(f, "the wallet's storage is damaged: {what}"),
            Self::Metadata { op, source } => write!(f, "cannot {op}: {source}"),
            Self::Journal { op, source } => write!(f, "cannot {op}: {source}"),
            Self::Full => write!(
                f,
                "the wallet holds {OBJECTS_MAX} objects of at most {OBJECT_MAX} bytes, its limit"
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ChainState {
    chain_id: [u8; 32],
    anchor: Digest,
    /// The anchor bundle's object digest; zero for the genesis anchor.
    bundle: Digest,
    balance: Option<(u64, u64)>,
}

type Objects<E> = variable::Journal<E, Vec<u8>>;

/// The store. Every mutation consumes it and gives it back only on success: after a failed or
/// cancelled commit nothing of it is left to read, and the command stops (W2).
pub struct WalletStore<E: commonware_storage::Context> {
    meta: Metadata<E, U64, Vec<u8>>,
    journal: Objects<E>,
    chain: ChainState,
    anchor: Anchor,
    /// Object `i` is at journal position `i`.
    index: Vec<(Kind, Digest)>,
}

fn corrupt(what: impl Into<String>) -> Error {
    Error::Corrupt { what: what.into() }
}

fn journal_err(op: &'static str) -> impl FnOnce(JournalError) -> Error {
    move |source| match source {
        JournalError::Corruption(detail) => corrupt(format!("{OBJECTS}: {detail}")),
        source => Error::Journal { op, source },
    }
}

/// Recovering committed objects (W3): only a failure of the machine's I/O is an error to retry;
/// anything CW finds wrong with the stored bytes or their layout is corruption.
fn recovery_err(op: &'static str) -> impl FnOnce(JournalError) -> Error {
    use commonware_runtime::Error as Rt;
    move |source| match source {
        JournalError::Runtime(
            Rt::ReadFailed
            | Rt::WriteFailed
            | Rt::Aborted
            | Rt::Timeout
            | Rt::PartitionCreationFailed(_)
            | Rt::BlobAlreadyOpen(..)
            | Rt::BlobOpenFailed(..)
            | Rt::BlobResizeFailed(..)
            | Rt::BlobSyncFailed(..)
            | Rt::Io(_),
        ) => Error::Journal { op, source },
        source => corrupt(format!("{OBJECTS}: {source}")),
    }
}

fn meta_err(op: &'static str) -> impl FnOnce(MetaError) -> Error {
    move |source| match source {
        MetaError::Corruption(detail) => corrupt(format!("{PARTITION}: {detail}")),
        source => Error::Metadata { op, source },
    }
}

fn objects_config() -> variable::Config<(commonware_codec::RangeCfg<usize>, ())> {
    variable::Config {
        partition: OBJECTS.into(),
        items_per_section: NZU64!(256),
        compression: None,
        codec_config: ((0..=OBJECT_MAX).into(), ()),
        page_cache: CacheRef::new(NZU16!(4_096), NZUsize!(64)),
        write_buffer: NZUsize!(65_536),
        replay_buffer: NZUsize!(65_536),
    }
}

impl<E: commonware_storage::Context> WalletStore<E> {
    /// Opens the store for `pins`' chain (W3). The Metadata first, holding no key or exactly
    /// keys 2 and 3; then the journal with at most the index's count of objects, CW durably
    /// discarding any never committed. A store of another chain is replaced by this one's
    /// genesis state with an empty index, committed before its objects are discarded (X1d).
    /// A missing or damaged object, an object not matching its digest, or a stored anchor that
    /// E4 would not accept from the genesis anchor is corruption.
    pub async fn open(context: E, pins: &Pins) -> Result<(Self, Opened), Error> {
        let config = Config {
            partition: PARTITION.into(),
            codec_config: ((0..=VALUE_MAX).into(), ()),
        };
        let meta = Metadata::<E, U64, Vec<u8>>::init(context.child("meta"), config)
            .await
            .map_err(meta_err("open the wallet's storage"))?;
        let mut keys: Vec<u64> = meta
            .keys()
            .map(|k| u64::from_be_bytes(k.as_ref().try_into().unwrap_or([0xff; 8])))
            .collect();
        keys.sort_unstable();
        if !keys.is_empty() && keys != [CHAIN, INDEX] {
            return Err(corrupt(format!(
                "{PARTITION} holds keys {keys:?}, not the chain state and the object index"
            )));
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
        let (meta, chain, index, opened) = match stored {
            Some(chain) if chain.chain_id == pins.chain_id().0 => {
                (meta, chain, index, Opened::Resumed)
            }
            stored => {
                let meta = write_state(meta, &fresh, &[]).await?;
                let opened = if stored.is_some() {
                    Opened::Reset
                } else {
                    Opened::Fresh
                };
                (meta, fresh, Vec::new(), opened)
            }
        };
        let journal = Objects::init_at_most(
            context.child("objects"),
            objects_config(),
            index.len() as u64,
        )
        .await
        .map_err(recovery_err("open the wallet's objects"))?;
        let bounds = journal.bounds();
        if bounds != (0..index.len() as u64) {
            return Err(corrupt(format!(
                "{OBJECTS} holds objects {bounds:?}, not the {} committed",
                index.len()
            )));
        }
        let mut store = Self {
            meta,
            journal,
            chain,
            anchor: genesis,
            index,
        };
        for i in 0..store.index.len() {
            store.read(i).await?;
        }
        store.anchor = store.load_anchor(pins).await?;
        Ok((store, opened))
    }

    pub fn anchor(&self) -> &Anchor {
        &self.anchor
    }

    pub fn balance(&self) -> Option<(u64, u64)> {
        self.chain.balance
    }

    /// The committed objects of `kind`, in commit order, each checked against its digest.
    pub async fn objects(&self, kind: Kind) -> Result<Vec<Vec<u8>>, Error> {
        let mut out = Vec::new();
        for (i, (k, _)) in self.index.iter().enumerate() {
            if *k == kind {
                out.push(self.read(i).await?);
            }
        }
        Ok(out)
    }

    /// W2: the new objects are appended to the journal and the journal synced; then the
    /// Metadata keys are written and the Metadata synced, the one commit point. An object
    /// already committed is not appended again. On any error, or if the future is dropped, the
    /// store is gone.
    pub async fn commit(mut self, change: Change) -> Result<Self, Error> {
        let mut index = self.index.clone();
        let mut chain = self.chain;
        let mut new = Vec::new();
        for (kind, bytes) in &change.objects {
            new.push((*kind, bytes.clone()));
        }
        if let Some((anchor, finalization)) = &change.anchor {
            let mut bundle = anchor.header.encode().to_vec();
            bundle.extend_from_slice(finalization);
            chain.anchor = anchor.digest;
            chain.bundle = Sha256::hash(&[&bundle]);
            new.push((Kind::Anchor, bundle));
        }
        if let Some(balance) = change.balance {
            chain.balance = Some(balance);
        }
        for (kind, bytes) in new {
            let digest = Sha256::hash(&[&bytes]);
            if index.iter().any(|(_, d)| *d == digest) {
                continue;
            }
            if index.len() >= OBJECTS_MAX || bytes.len() > OBJECT_MAX {
                return Err(Error::Full);
            }
            let (journal, _) = self
                .journal
                .append(&bytes)
                .await
                .map_err(journal_err("write the wallet's objects"))?;
            self.journal = journal;
            index.push((kind, digest));
        }
        self.journal = self
            .journal
            .sync()
            .await
            .map_err(journal_err("sync the wallet's objects"))?;
        self.meta = write_state(self.meta, &chain, &index).await?;
        (self.chain, self.index) = (chain, index);
        if let Some((anchor, _)) = change.anchor {
            self.anchor = anchor;
        }
        Ok(self)
    }

    async fn read(&self, i: usize) -> Result<Vec<u8>, Error> {
        let bytes = self
            .journal
            .read(i as u64)
            .await
            .map_err(recovery_err("read the wallet's objects"))?;
        if Sha256::hash(&[&bytes]) != self.index[i].1 {
            return Err(corrupt(format!(
                "{OBJECTS} object {i} does not match its digest"
            )));
        }
        Ok(bytes)
    }

    /// The committed anchor: the genesis one, or its bundle's header and finalization, accepted
    /// again by E4 from the genesis anchor, whose digest must be the stored one.
    async fn load_anchor(&self, pins: &Pins) -> Result<Anchor, Error> {
        let genesis = Anchor::genesis(pins);
        if self.chain.bundle == Digest::from([0; 32]) {
            return (genesis.digest == self.chain.anchor)
                .then_some(genesis)
                .ok_or_else(|| corrupt("the anchor is not the genesis"));
        }
        let at = self
            .index
            .iter()
            .position(|e| *e == (Kind::Anchor, self.chain.bundle))
            .ok_or_else(|| corrupt("the anchor's bundle is not indexed"))?;
        let bundle = self.read(at).await?;
        let (header, finalization) = bundle
            .split_at_checked(HEADER_M1)
            .ok_or_else(|| corrupt("the anchor's bundle is truncated"))?;
        match genesis.accept(pins, header, finalization) {
            Ok(Some(anchor)) if anchor.digest == self.chain.anchor => Ok(anchor),
            _ => Err(corrupt("the anchor's bundle is not an accepted anchor")),
        }
    }
}

/// Writes keys 2 and 3 and syncs the Metadata, the commit point (W2 step 3).
async fn write_state<E: commonware_storage::Context>(
    mut meta: Metadata<E, U64, Vec<u8>>,
    chain: &ChainState,
    index: &[(Kind, Digest)],
) -> Result<Metadata<E, U64, Vec<u8>>, Error> {
    meta.put(U64::new(CHAIN), encode_chain(chain));
    meta.put(U64::new(INDEX), encode_index(index));
    meta.sync()
        .await
        .map_err(meta_err("commit the wallet's storage"))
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
            // Canonical: each digest once, as `commit` writes it.
            let distinct: std::collections::BTreeSet<_> = index.iter().map(|(_, d)| d).collect();
            (distinct.len() == index.len())
                .then_some(index)
                .ok_or_else(bad)
        })
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
