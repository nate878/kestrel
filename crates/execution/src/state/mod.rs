//! State scheme 1 over Commonware's QMDB (storage spec Q1–Q6; wallet-trust S1–S3).
//!
//! One `current::ordered::variable` database holds every account record. A block's changes are
//! one batch, merkleized on its parent's batch while the block is unfinalized (Q3) and applied
//! only once it is finalized. The header's `state_root` is [`scheme1`] of the canonical root.

mod config;
#[cfg(test)]
mod root_tests;
mod sync;
#[cfg(test)]
pub(crate) mod sync_fixtures;
#[cfg(test)]
mod sync_tests;
/// Refuses a value outside `VALUE_MIN..=VALUE_MAX` bytes (Q1). The store runs it before its
/// codec sizes a block, since CW's `encode_size` panics on a length over `u32::MAX`.
pub(crate) fn check_values(changes: &Changes) -> Result<(), Error> {
    for (key, value) in changes {
        if let Some(v) = value
            && !(VALUE_MIN..=VALUE_MAX).contains(&v.len())
        {
            return Err(Error::ValueLength {
                key: key.clone(),
                len: v.len(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
mod window;

use std::{collections::BTreeMap, num::NonZeroUsize, sync::Arc};

// The protocol crate owns scheme 1 (protocol P6).
pub(crate) use kestrel_protocol::state::scheme1;

use commonware_codec::RangeCfg;
use commonware_cryptography::{Sha256, sha256::Digest};
use commonware_parallel::Strategy;
use commonware_runtime::{Spawner, buffer::paged::CacheRef};
use commonware_storage::{
    journal::{authenticated::Config as MerkleConfig, contiguous::variable::Config as LogConfig},
    merkle::mmr,
    qmdb::{
        self,
        any::ordered::Update,
        current::{
            self,
            batch::MerkleizedBatch,
            ordered::{
                proof::constant::{ExclusionProof, KeyValueProof},
                variable,
            },
        },
        value::VariableEncoding,
    },
    translator::OrderedTranslator,
};
use commonware_utils::{NZU16, NZU64, NZUsize, sequence::FixedBytes};
pub use kestrel_protocol::state::Record;

pub(crate) use config::COMPRESSION;
pub use config::{PINNED, StorageParams};
pub use sync::{
    BUFFERED_BYTES_MAX, BUFFERED_OPS_MAX, CHUNK_OPS, FETCH_BATCH, OP_MAX, OUTSTANDING, Offer, Op,
    Peer, REQUEST_TIMEOUT, Reject, SyncError, WINDOW, Witness, read_response, response_cfg,
};

/// Bitmap chunk size N (root-relevant).
pub const CHUNK_BYTES: usize = 32;
/// Key size: the 32-byte account hash (root-relevant).
pub const KEY_BYTES: usize = 32;
/// Value length bounds, wallet-trust B1 (root-relevant through the codec).
pub const VALUE_MIN: usize = 1;
pub const VALUE_MAX: usize = 4_096;

pub type Family = mmr::Family;
pub type Key = FixedBytes<KEY_BYTES>;

/// The state key of `account`'s record of `kind`: `H(tag, account hash)` (execution spec A2).
pub fn record_key(kind: Record, account: &Key) -> Key {
    let mut hash = [0; KEY_BYTES];
    hash.copy_from_slice(account);
    Key::new(kind.key(&hash))
}
pub type Value = Vec<u8>;
/// The value encoding the database and every proof use.
pub type Encoding = VariableEncoding<Value>;
pub type QmdbError = qmdb::Error<Family>;

/// The pinned database. The translator `T` and strategy `S` are node-local (storage spec T9 (f)).
pub type Db<E, T, S> = variable::Db<Family, E, Key, Value, Sha256, T, CHUNK_BYTES, S>;
/// A block's merkleized, unapplied state changes.
pub type Batch<S> = Arc<MerkleizedBatch<Family, Digest, Update<Key, Encoding>, CHUNK_BYTES, S>>;
pub type PresentProof = KeyValueProof<Family, Key, Digest, CHUNK_BYTES>;
pub type AbsentProof = ExclusionProof<Family, Key, Encoding, Digest, CHUNK_BYTES>;

/// A block's state changes: each touched key once, with its final value or `None` to delete
/// (wallet-trust S3). A map, so a key cannot appear twice.
pub type Changes = BTreeMap<Key, Option<Value>>;

/// Where a node keeps its state, and the node-local choices that cannot change a root.
#[derive(Clone)]
pub struct Layout<T, S> {
    /// Prefix of every storage partition this module uses.
    pub prefix: String,
    pub translator: T,
    pub strategy: S,
}

#[derive(Debug)]
pub enum Error {
    /// The data directory holds no storage configuration ID (Q1).
    ConfigIdMissing,
    /// The stored ID is not this binary's (Q1).
    ConfigIdMismatch {
        stored: [u8; 32],
        expected: [u8; 32],
    },
    /// Creating state in a data directory that already has an ID.
    ConfigIdExists {
        stored: [u8; 32],
    },
    /// `create` found a database that already holds operations: an earlier `create` stopped
    /// after committing genesis and before recording the ID, or a handover's staging marker.
    /// Wipe the data directory.
    NotFresh,
    /// `sync` found another binary's staging marker: that handover's files are not this
    /// format's (storage spec Y5 step 0).
    StagingMismatch {
        stored: [u8; 32],
        expected: [u8; 32],
    },
    /// A value outside `VALUE_MIN..=VALUE_MAX` bytes was staged (Q1).
    ValueLength {
        key: Key,
        len: usize,
    },
    /// The batch is not on the applied state's chain: a sibling was applied instead (Q3).
    StaleBatch,
    Metadata {
        op: &'static str,
        source: commonware_storage::metadata::Error,
    },
    Qmdb {
        op: &'static str,
        source: QmdbError,
    },
    /// CW's sync engine failed one of its own invariants (Y1.5): local, never the peer's.
    SyncEngine(String),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::ConfigIdMissing => write!(f, "no storage configuration ID in the data directory"),
            Self::ConfigIdMismatch { .. } => {
                write!(f, "the storage configuration ID differs from this binary's")
            }
            Self::ConfigIdExists { .. } => write!(f, "the data directory already holds state"),
            Self::StagingMismatch { .. } => write!(
                f,
                "the data directory holds another storage format's unfinished handover"
            ),
            Self::NotFresh => write!(
                f,
                "an earlier create stopped part-way; wipe the data directory"
            ),
            Self::ValueLength { len, .. } => {
                write!(f, "state value of {len} bytes is outside 1..=4096")
            }
            Self::StaleBatch => write!(f, "state batch is not on the applied chain"),
            Self::Metadata { op, source } => write!(f, "{op}: {source}"),
            Self::Qmdb { op, source } => write!(f, "{op}: {source}"),
            Self::SyncEngine(e) => write!(f, "the state sync engine: {e}"),
        }
    }
}

impl std::error::Error for Error {}

fn qmdb(op: &'static str) -> impl FnOnce(QmdbError) -> Error {
    move |source| Error::Qmdb { op, source }
}

/// The value codec: CW rejects any other length when it reads the log (Q1).
fn value_codec() -> ValueCodec {
    (RangeCfg::new(VALUE_MIN..=VALUE_MAX), ())
}

/// Operations per state log section (F4; owner, 2026-12-12): node-local, and in the
/// configuration ID, since it places operations on disk.
pub(crate) const PRODUCTION_ITEMS_PER_SECTION: u64 = 1 << 16;
#[cfg(not(test))]
const ITEMS_PER_SECTION: u64 = PRODUCTION_ITEMS_PER_SECTION;
/// Tests use 4,096, like the archive's small test section, so QMDB's pruning and a resumed
/// sync's reuse of sealed sections are exercised without hundreds of thousands of operations.
#[cfg(test)]
pub(crate) const ITEMS_PER_SECTION: u64 = 4_096;

/// Node-local storage tuning; none of it changes a root.
const PAGE_SIZE: u16 = 4_096;
const PAGE_CACHE_PAGES: usize = 1_024;
const IO_BUFFER: usize = 1 << 16;

/// QMDB's configuration with the pinned codec: `(key config, value config)`.
type QmdbConfig<T, S> = current::Config<T, LogConfig<((), ValueCodec)>, S>;
type ValueCodec = (RangeCfg<usize>, ());

fn qmdb_config<T: OrderedTranslator, S: Strategy>(
    layout: &Layout<T, S>,
    value_cfg: ValueCodec,
) -> QmdbConfig<T, S> {
    let p = &layout.prefix;
    current::Config {
        merkle: MerkleConfig {
            partition: format!("{p}-state-merkle"),
            resident_height: Default::default(),
            replay_buffer: NZUsize!(IO_BUFFER),
            strategy: layout.strategy.clone(),
        },
        log: LogConfig {
            partition: format!("{p}-state-log"),
            items_per_section: NZU64!(ITEMS_PER_SECTION),
            compression: COMPRESSION,
            codec_config: ((), value_cfg),
            page_cache: CacheRef::new(NZU16!(PAGE_SIZE), NZUsize!(PAGE_CACHE_PAGES)),
            write_buffer: NZUsize!(IO_BUFFER),
            replay_buffer: NZUsize!(IO_BUFFER),
        },
        grafted_metadata_partition: format!("{p}-state-grafted"),
        translator: layout.translator.clone(),
        init_cache: Some(NZUsize!(IO_BUFFER)),
        init_buffer: NZUsize!(1 << 21),
        init_concurrency: NonZeroUsize::MIN,
    }
}

fn config_partition(prefix: &str) -> String {
    format!("{prefix}-state-config")
}

/// A data directory's staging marker, read where no configuration ID is (Y5 step 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Staging {
    /// This binary's ID: an unfinished handover of this format.
    Ours,
    /// Another binary's ID: an unfinished handover of another format.
    Stale,
    /// No marker: no handover began here.
    Missing,
}

/// The applied state of one node.
pub struct State<E: commonware_storage::Context + Spawner, T: OrderedTranslator, S: Strategy> {
    db: Db<E, T, S>,
}

impl<E, T, S> State<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Creates state in an empty data directory: applies the genesis set as one batch onto the
    /// empty database, like any block, and records the configuration ID last, so a stop part-way
    /// leaves no state that [`Self::open`] accepts (storage spec Q1, Q2).
    pub async fn create(
        context: E,
        layout: &Layout<T, S>,
        genesis: &Changes,
    ) -> Result<Self, Error> {
        let state = Self::fresh(context.child("fresh"), layout).await?;
        let batch = state.stage(None, genesis).await?;
        let state = state.apply(batch).await?;
        Self::record_id(context.child("config_write"), layout).await?;
        Ok(state)
    }

    /// Opens an empty database in a data directory with no configuration ID: the first half of
    /// [`Self::create`], for a caller that commits genesis across several stores.
    pub(crate) async fn fresh(context: E, layout: &Layout<T, S>) -> Result<Self, Error> {
        let partition = config_partition(&layout.prefix);
        config::require_no_id(context.child("config"), partition).await?;
        let state = Self::init(context.child("create"), layout, value_codec()).await?;
        // A fresh database holds only its initial commit.
        if *state.db.bounds().end != 1 {
            return Err(Error::NotFresh);
        }
        Ok(state)
    }

    /// Refuses a data directory that holds a configuration ID: it already opens (Q1, Y5).
    /// Otherwise, what the handover's staging marker says (Y5 step 0).
    pub(crate) async fn staging(context: E, layout: &Layout<T, S>) -> Result<Staging, Error> {
        Ok(
            match config::staging(context, config_partition(&layout.prefix)).await? {
                None => Staging::Missing,
                Some(id) if id == PINNED.id() => Staging::Ours,
                Some(_) => Staging::Stale,
            },
        )
    }

    /// Writes this binary's ID as the handover's staging marker, synced (Y5 step 0).
    pub(crate) async fn mark_staging(context: E, layout: &Layout<T, S>) -> Result<(), Error> {
        config::write_staging(context, config_partition(&layout.prefix), PINNED.id()).await
    }

    /// Records the configuration ID: the last step of creating storage (Q1).
    pub(crate) async fn record_id(context: E, layout: &Layout<T, S>) -> Result<(), Error> {
        config::write_id(context, config_partition(&layout.prefix), PINNED.id()).await
    }

    /// Sets or clears the staging marker in `prefix`'s directory (storage spec Y5 step 0).
    #[cfg(test)]
    pub(crate) async fn set_staging(context: E, prefix: &str, id: Option<[u8; 32]>) {
        config::set_staging(context, config_partition(prefix), id).await;
    }

    /// Opens existing state. Refuses before Commonware opens any database unless the stored
    /// configuration ID is this binary's (Q1).
    pub async fn open(context: E, layout: &Layout<T, S>) -> Result<Self, Error> {
        config::check_id(
            context.child("config"),
            config_partition(&layout.prefix),
            PINNED.id(),
        )
        .await?;
        Self::init(context, layout, value_codec()).await
    }

    async fn init(context: E, layout: &Layout<T, S>, value_cfg: ValueCodec) -> Result<Self, Error> {
        let db = Db::init(context.child("state"), qmdb_config(layout, value_cfg), None)
            .await
            .map_err(qmdb("open the state database"))?;
        Ok(Self { db })
    }

    /// Merkleizes one block's changes on `parent`, or on the applied state if `None` (Q2, Q3).
    /// Every value is length-checked first, since CW encodes appends without its codec bounds.
    pub async fn stage(
        &self,
        parent: Option<&Batch<S>>,
        changes: &Changes,
    ) -> Result<Batch<S>, Error> {
        let mut batch = match parent {
            Some(p) => p.new_batch::<Sha256>(),
            None => self.db.new_batch(),
        };
        check_values(changes)?;
        for (key, value) in changes {
            batch = batch.write(key.clone(), value.clone());
        }
        batch.merkleize(&self.db).await.map_err(|e| match e {
            QmdbError::StaleBatch => Error::StaleBatch,
            e => Error::Qmdb {
                op: "merkleize a state batch",
                source: e,
            },
        })
    }

    /// Applies one finalized block's batch and commits it durably. A batch whose sibling was
    /// applied is refused and the state is unchanged (Q3). The caller passes each block's own
    /// batch in parent order, never a descendant's (storage spec G2).
    pub async fn apply(self, batch: Batch<S>) -> Result<Self, Error> {
        if self.db.validate_batch(&batch).is_err() {
            return Err(Error::StaleBatch);
        }
        let db = self
            .db
            .apply_batch(batch)
            .await
            .map_err(qmdb("apply a state batch"))?;
        let db = db.commit().await.map_err(qmdb("commit state"))?;
        Ok(Self { db })
    }

    /// The canonical root of the applied state.
    pub fn root(&self) -> Digest {
        self.db.root()
    }

    pub async fn get(&self, key: &Key) -> Result<Option<Value>, Error> {
        self.db.get(key).await.map_err(qmdb("read state"))
    }

    /// `key`'s value in `parent`'s staged state, read through its chain to the applied state
    /// (CW's `MerkleizedBatch::get`), or in the applied state when `parent` is `None` (Q3).
    pub async fn get_at(
        &self,
        parent: Option<&Batch<S>>,
        key: &Key,
    ) -> Result<Option<Value>, Error> {
        match parent {
            None => self.get(key).await,
            Some(batch) => batch
                .get(key, &self.db)
                .await
                .map_err(qmdb("read staged state")),
        }
    }

    /// A proof of `key`'s present value against [`Self::root`] (wallet-trust S1).
    pub async fn prove_present(&self, key: &Key) -> Result<(PresentProof, Value), Error> {
        self.db
            .key_value_proof(key)
            .await
            .map_err(qmdb("build a present-value proof"))
    }

    /// A proof that `key` is absent, in either of CW's forms (Q5).
    pub async fn prove_absent(&self, key: &Key) -> Result<AbsentProof, Error> {
        self.db
            .exclusion_proof(key)
            .await
            .map_err(qmdb("build an absence proof"))
    }

    /// The operations the log holds: from the oldest retained up to the tip, whose end is the
    /// state's size (Y6.2).
    pub(crate) fn retained(&self) -> core::ops::Range<u64> {
        let bounds = self.db.bounds();
        *bounds.start..*bounds.end
    }

    /// QMDB's sync boundary: its inactivity floor rounded down to a bitmap chunk (tests only).
    #[cfg(test)]
    pub(crate) fn boundary(&self) -> u64 {
        *self.db.sync_boundary()
    }

    /// Prunes the operation log to QMDB's sync boundary, its inactivity floor rounded down to a
    /// bitmap chunk; roots and tip proofs are unchanged.
    pub async fn prune(self) -> Result<Self, Error> {
        let boundary = self.db.sync_boundary();
        let db = self.db.prune(boundary).await.map_err(qmdb("prune state"))?;
        Ok(Self { db })
    }
}
