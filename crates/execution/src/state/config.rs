//! The pinned state instance and its storage configuration ID (storage spec Q1).

use commonware_cryptography::{Hasher as _, Sha256};
use commonware_storage::metadata::{Config as MetadataConfig, Metadata};
use commonware_utils::sequence::{FixedBytes, U64};

use super::{CHUNK_BYTES, Error, KEY_BYTES, VALUE_MAX, VALUE_MIN};

/// Domain tag of the storage configuration ID (storage spec, QMDB instance).
const CONFIG_ID_TAG: &[u8] = b"KESTREL-STORAGE-CONFIG";

/// CW's compression for every store that offers it (the state log, the archive's values and
/// the WAL): none. Whether it is on is in the ID, since CW requires it to stay fixed.
pub(crate) const COMPRESSION: Option<u8> = None;

/// The Metadata key holding the ID in the node's config partition.
const CONFIG_ID_KEY: U64 = U64::new(0);

/// The Metadata key holding the handover's staging marker beside the ID (storage spec Y5 step 0).
const STAGING_KEY: U64 = U64::new(1);

/// Every root-relevant parameter of state scheme 1 and the history MMR, the retained-block
/// archive's and WAL entry's layouts, and the Commonware version. Two nodes with the same ID compute the same
/// roots from the same blocks, and a data directory opens only under the layout that wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageParams {
    pub qmdb: &'static str,
    pub merkle_family: &'static str,
    pub hasher: &'static str,
    pub qmdb_bagging: &'static str,
    pub chunk_bytes: usize,
    pub key_bytes: usize,
    pub value_min: usize,
    pub value_max: usize,
    pub floor_policy: &'static str,
    pub commit_metadata: &'static str,
    pub genesis: &'static str,
    pub history_family: &'static str,
    pub history_hasher: &'static str,
    pub history_bagging: &'static str,
    pub history_inactive_peaks: usize,
    /// The retained-block archive (storage spec R3). A directory without it has another ID and
    /// is recreated, not backfilled.
    pub retained_blocks: &'static str,
    /// The WAL entry's layout (storage spec O-S4): an older log refuses to open.
    pub wal_entry: &'static str,
    /// What places data on disk: node-local, but a directory read with other values is
    /// misread. Heights per archive section, nodes per history journal blob, operations per
    /// state log section; the page size of each paged journal (CW writes a checksum after
    /// every page): the WAL's and archive index's, the history's and the state log's; and the
    /// compression.
    pub archive_section: u64,
    pub history_blob: u64,
    pub state_section: u64,
    pub store_page: u64,
    pub history_page: u64,
    pub state_page: u64,
    /// Whether CW compresses stored values; CW requires it to stay fixed while they are kept.
    pub compressed: bool,
    /// The bounds the archive's and WAL's codecs decode with: header length, receipts and
    /// changes per block. Tightening one would refuse frames already stored.
    pub header_min: usize,
    pub header_max: usize,
    pub max_receipts: usize,
    pub max_changes: usize,
    /// The other bounds a stored frame is read or replayed with: the header's version, the
    /// receipt's width, the WAL entry's bytes and the WAL blocks G4 reads at restart.
    pub header_version: u8,
    pub receipt_bytes: usize,
    pub max_entry_bytes: usize,
    /// A synced WAL entry's finalization bound (execution spec, WAL entry).
    pub max_finalization: usize,
    pub max_replay_blocks: usize,
    /// The boundary record's layout (G2).
    pub boundary_record: &'static str,
    /// Kestrel's storage format version: everything else Kestrel writes or reads back that no
    /// field here derives from the code (partition names, record keys and schemas, the header's
    /// field offsets, the domain tags G4's replay checks). Any change to those bumps it.
    pub format_version: u32,
    pub commonware: &'static str,
}

/// The one instance every validator and public node runs. The numeric fields are the constants
/// the database is built with, so the ID cannot drift from the code.
pub const PINNED: StorageParams = StorageParams {
    qmdb: "qmdb::current::ordered::variable",
    merkle_family: "merkle::mmr",
    hasher: "Sha256",
    qmdb_bagging: "BackwardFold",
    chunk_bytes: CHUNK_BYTES,
    key_bytes: KEY_BYTES,
    value_min: VALUE_MIN,
    value_max: VALUE_MAX,
    floor_policy: "floor::Proportional",
    commit_metadata: "none",
    genesis: "one batch onto an empty database",
    history_family: "merkle::mmr",
    history_hasher: "merkle::hasher::Standard<Sha256>",
    history_bagging: "ForwardFold",
    history_inactive_peaks: 0,
    retained_blocks: "archive::prunable by height and block digest: header and receipts; Metadata floor",
    wal_entry: "journal::segmented::variable by height: (kind u8, header, changes, receipts, finalization); kind 0 finalized block, 1 synced boundary with its finalization",
    archive_section: crate::store::PRODUCTION_SECTION,
    history_blob: crate::history::PRODUCTION_ITEMS_PER_BLOB,
    state_section: super::PRODUCTION_ITEMS_PER_SECTION,
    store_page: crate::store::PAGE_SIZE as u64,
    history_page: crate::history::PAGE_SIZE as u64,
    state_page: super::PAGE_SIZE as u64,
    compressed: COMPRESSION.is_some(),
    header_min: crate::store::HEADER_PREFIX,
    header_max: crate::store::HEADER_MAX,
    max_receipts: crate::store::MAX_RECEIPTS,
    max_changes: crate::store::MAX_CHANGES,
    header_version: crate::store::HEADER_VERSION,
    receipt_bytes: crate::receipts::RECEIPT_BYTES,
    max_entry_bytes: crate::store::MAX_ENTRY_BYTES,
    max_finalization: crate::store::FINALIZATION_MAX,
    max_replay_blocks: crate::store::MAX_REPLAY_BLOCKS,
    boundary_record: "Metadata key 0: height u64, block digest, canonical state root, history leaves u64, history root",
    format_version: 3,
    commonware: "2026.11.0 2a4fd93",
};

impl StorageParams {
    /// `H("KESTREL-STORAGE-CONFIG", encoding)`: each field in declaration order as a u32
    /// big-endian length and its bytes. Strings as UTF-8; sizes and counts as u64 big-endian;
    /// the compression flag and the header's version as one byte; the format version as u32
    /// big-endian.
    pub fn id(&self) -> [u8; 32] {
        let numbers = |n: usize| (n as u64).to_be_bytes();
        let fields: [&[u8]; 36] = [
            self.qmdb.as_bytes(),
            self.merkle_family.as_bytes(),
            self.hasher.as_bytes(),
            self.qmdb_bagging.as_bytes(),
            &numbers(self.chunk_bytes),
            &numbers(self.key_bytes),
            &numbers(self.value_min),
            &numbers(self.value_max),
            self.floor_policy.as_bytes(),
            self.commit_metadata.as_bytes(),
            self.genesis.as_bytes(),
            self.history_family.as_bytes(),
            self.history_hasher.as_bytes(),
            self.history_bagging.as_bytes(),
            &numbers(self.history_inactive_peaks),
            self.retained_blocks.as_bytes(),
            self.wal_entry.as_bytes(),
            &self.archive_section.to_be_bytes(),
            &self.history_blob.to_be_bytes(),
            &self.state_section.to_be_bytes(),
            &self.store_page.to_be_bytes(),
            &self.history_page.to_be_bytes(),
            &self.state_page.to_be_bytes(),
            &[u8::from(self.compressed)],
            &numbers(self.header_min),
            &numbers(self.header_max),
            &numbers(self.max_receipts),
            &numbers(self.max_changes),
            &[self.header_version],
            &numbers(self.receipt_bytes),
            &numbers(self.max_entry_bytes),
            &numbers(self.max_finalization),
            &numbers(self.max_replay_blocks),
            self.boundary_record.as_bytes(),
            &self.format_version.to_be_bytes(),
            self.commonware.as_bytes(),
        ];
        let mut encoding = Vec::new();
        for f in fields {
            encoding.extend_from_slice(&(f.len() as u32).to_be_bytes());
            encoding.extend_from_slice(f);
        }
        Sha256::hash(&[CONFIG_ID_TAG, &encoding]).0
    }
}

fn bytes(id: &FixedBytes<32>) -> [u8; 32] {
    let mut out = [0; 32];
    out.copy_from_slice(id.as_ref());
    out
}

type IdStore<E> = Metadata<E, U64, FixedBytes<32>>;

/// The names of CW `Metadata`'s two copies (`commonware-storage` `metadata/storage.rs`,
/// `BLOB_NAMES`).
const COPIES: [&[u8]; 2] = [b"left", b"right"];

/// Opens the configuration partition. If it holds a key, it first syncs twice: CW's `init`
/// adopts the newer valid copy and rewrites it whole at the next sync, so both copies then hold
/// what is returned, and a copy a stop between two syncs left behind never outlives this read
/// (Q1, decision 0029). An empty partition is not written.
async fn id_store<E: commonware_storage::Context>(
    context: E,
    partition: String,
) -> Result<IdStore<E>, Error> {
    let cfg = MetadataConfig {
        partition,
        codec_config: (),
    };
    let store = IdStore::init(context, cfg)
        .await
        .map_err(|source| Error::Metadata {
            op: "open the storage configuration ID",
            source,
        })?;
    if store.get(&CONFIG_ID_KEY).is_none() && store.get(&STAGING_KEY).is_none() {
        return Ok(store);
    }
    let rewrite = |source| Error::Metadata {
        op: "rewrite both copies of the storage configuration ID",
        source,
    };
    let store = store.sync().await.map_err(rewrite)?;
    store.sync().await.map_err(rewrite)
}

/// Refuses a data directory that already holds an ID, or a handover's staging marker (Q1).
pub(super) async fn require_no_id<E: commonware_storage::Context>(
    context: E,
    partition: String,
) -> Result<(), Error> {
    match staging(context, partition).await? {
        Some(_) => Err(Error::NotFresh),
        None => Ok(()),
    }
}

/// Puts `id` under `key` and syncs twice, so both of CW's alternating copies hold it: one
/// damaged copy then hides nothing behind an older one (Q1).
async fn put_both<E: commonware_storage::Context>(
    store: IdStore<E>,
    key: U64,
    id: [u8; 32],
    op: &'static str,
) -> Result<(), Error> {
    let metadata = |source| Error::Metadata { op, source };
    let store = store
        .put_sync(key, FixedBytes::new(id))
        .await
        .map_err(metadata)?;
    store.sync().await.map_err(metadata)?;
    Ok(())
}

/// Refuses a data directory that holds an ID; otherwise returns the handover's staging marker,
/// the ID its files were written under, if any (Y5 step 0).
pub(super) async fn staging<E: commonware_storage::Context>(
    context: E,
    partition: String,
) -> Result<Option<[u8; 32]>, Error> {
    let store = id_store(context, partition).await?;
    if let Some(stored) = store.get(&CONFIG_ID_KEY) {
        return Err(Error::ConfigIdExists {
            stored: bytes(stored),
        });
    }
    Ok(store.get(&STAGING_KEY).map(bytes))
}

/// Writes the staging marker `id` and syncs it (Y5 step 0).
pub(super) async fn write_staging<E: commonware_storage::Context>(
    context: E,
    partition: String,
    id: [u8; 32],
) -> Result<(), Error> {
    let store = id_store(context, partition).await?;
    put_both(
        store,
        STAGING_KEY,
        id,
        "write the handover's staging marker",
    )
    .await
}

/// Records `id` and syncs it. Called once genesis is committed.
pub(super) async fn write_id<E: commonware_storage::Context>(
    context: E,
    partition: String,
    id: [u8; 32],
) -> Result<(), Error> {
    let store = id_store(context, partition).await?;
    if let Some(stored) = store.get(&CONFIG_ID_KEY) {
        return Err(Error::ConfigIdExists {
            stored: bytes(stored),
        });
    }
    put_both(
        store,
        CONFIG_ID_KEY,
        id,
        "write the storage configuration ID",
    )
    .await
}

/// Requires the stored ID to equal `id`. A missing ID (including both Metadata copies lost to
/// corruption) refuses like a different one.
pub(super) async fn check_id<E: commonware_storage::Context>(
    context: E,
    partition: String,
    id: [u8; 32],
) -> Result<(), Error> {
    // CW's `init` creates any of its two copies that is missing, so a partition holding
    // neither is refused before it, and creates nothing (network D2), as the signer record's
    // open. One copy left is CW's to recover (Q1): `init` may then recreate the other, even
    // when the ID it holds is refused below.
    let names = match context.scan(&partition).await {
        Err(commonware_runtime::Error::PartitionMissing(_)) => return Err(Error::ConfigIdMissing),
        Err(e) => {
            return Err(Error::Metadata {
                op: "list the storage configuration ID's copies",
                source: commonware_storage::metadata::Error::Runtime(e),
            });
        }
        Ok(names) => names,
    };
    if !names.iter().any(|n| COPIES.contains(&n.as_slice())) {
        return Err(Error::ConfigIdMissing);
    }
    let store = id_store(context, partition).await?;
    match store.get(&CONFIG_ID_KEY).map(bytes) {
        None => Err(Error::ConfigIdMissing),
        Some(stored) if stored != id => Err(Error::ConfigIdMismatch {
            stored,
            expected: id,
        }),
        Some(_) => Ok(()),
    }
}

/// Sets or clears the staging marker, as an unfinished handover under `id` would leave it.
#[cfg(test)]
pub(super) async fn set_staging<E: commonware_storage::Context>(
    context: E,
    partition: String,
    id: Option<[u8; 32]>,
) {
    let mut store = id_store(context, partition).await.unwrap();
    match id {
        Some(id) => drop(store.put(STAGING_KEY, FixedBytes::new(id))),
        None => drop(store.remove(&STAGING_KEY)),
    }
    drop(store.sync().await.unwrap());
}
