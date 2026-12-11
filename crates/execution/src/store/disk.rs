//! The storage boundary record (G2) and the write-ahead log of certified blocks (G1).

use super::{
    Error,
    block::{Block, Entry, entry_cfg},
};
use commonware_codec::{Buf, EncodeSize, Read, ReadExt as _, Write};
use commonware_cryptography::sha256::Digest;
use commonware_runtime::BufMut;
use commonware_runtime::{ReadOptions, buffer::paged::CacheRef};
use commonware_storage::{
    journal::segmented::variable::{Config as JournalConfig, Journal},
    metadata::{Config as MetadataConfig, Metadata},
};
use commonware_utils::{NZU16, NZUsize, sequence::U64};

/// The single durable record of the height both stores are committed to, and the roots they
/// must then have (G2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Boundary {
    pub height: u64,
    pub digest: Digest,
    /// The canonical state root r_h; scheme1(r_h) is header(h).`state_root`.
    pub state_root: Digest,
    /// The history MMR's leaf count h + 1 and root m_{h+1}.
    pub history_leaves: u64,
    pub history_root: Digest,
}

impl Write for Boundary {
    fn write(&self, buf: &mut impl BufMut) {
        self.height.write(buf);
        self.digest.write(buf);
        self.state_root.write(buf);
        self.history_leaves.write(buf);
        self.history_root.write(buf);
    }
}

impl EncodeSize for Boundary {
    fn encode_size(&self) -> usize {
        8 + 32 + 32 + 8 + 32
    }
}

impl Read for Boundary {
    type Cfg = ();

    fn read_cfg(buf: &mut impl Buf, _: &()) -> Result<Self, commonware_codec::Error> {
        Ok(Self {
            height: u64::read(buf)?,
            digest: Digest::read(buf)?,
            state_root: Digest::read(buf)?,
            history_leaves: u64::read(buf)?,
            history_root: Digest::read(buf)?,
        })
    }
}

const BOUNDARY_KEY: U64 = U64::new(0);

/// The boundary record's CW `Metadata` store, which keeps two checksummed copies.
pub(super) struct BoundaryStore<E: commonware_storage::Context> {
    metadata: Metadata<E, U64, Boundary>,
}

impl<E: commonware_storage::Context> BoundaryStore<E> {
    pub(super) async fn init(context: E, prefix: &str) -> Result<Self, Error> {
        let cfg = MetadataConfig {
            partition: format!("{prefix}-boundary"),
            codec_config: (),
        };
        let metadata = Metadata::init(context, cfg)
            .await
            .map_err(|source| Error::Metadata {
                op: "open the boundary record",
                source,
            })?;
        Ok(Self { metadata })
    }

    pub(super) fn get(&self) -> Option<Boundary> {
        self.metadata.get(&BOUNDARY_KEY).copied()
    }

    /// Writes and syncs the record: G2's commit point.
    pub(super) async fn put(self, record: Boundary) -> Result<Self, Error> {
        let metadata = self
            .metadata
            .put_sync(BOUNDARY_KEY, record)
            .await
            .map_err(|source| Error::Metadata {
                op: "write the boundary record",
                source,
            })?;
        Ok(Self { metadata })
    }
}

/// Node-local tuning.
const PAGE_SIZE: u16 = 4_096;
const PAGE_CACHE_PAGES: usize = 256;
const IO_BUFFER: usize = 1 << 16;

/// The write-ahead log: one CW segmented journal section per block height.
pub(super) struct Wal<E: commonware_storage::Context> {
    journal: Journal<E, Entry>,
}

impl<E: commonware_storage::Context> Wal<E> {
    /// Opens the log and returns every entry at or above `from`, in height order.
    pub(super) async fn init(
        context: E,
        prefix: &str,
        from: u64,
    ) -> Result<(Self, Vec<(u64, Block)>), Error> {
        let cfg = JournalConfig {
            partition: format!("{prefix}-wal"),
            compression: None,
            codec_config: entry_cfg(),
            page_cache: CacheRef::new(NZU16!(PAGE_SIZE), NZUsize!(PAGE_CACHE_PAGES)),
            write_buffer: NZUsize!(IO_BUFFER),
            replay_buffer: NZUsize!(IO_BUFFER),
        };
        let mut recovery = Journal::init(context, cfg, ReadOptions::default())
            .await
            .map_err(wal_err("open the write-ahead log"))?;
        let mut blocks = Vec::new();
        while let Some(item) = recovery.next().await {
            let (section, _, _, entry) = item.map_err(wal_err("replay the write-ahead log"))?;
            if section >= from {
                blocks.push((section, Block::from(entry)));
            }
        }
        let journal = recovery
            .finish()
            .map_err(wal_err("finish replaying the write-ahead log"))?;
        Ok((Self { journal }, blocks))
    }

    /// Appends `block` at `height` and syncs it (G1 step 3).
    pub(super) async fn append(self, height: u64, block: Block) -> Result<Self, Error> {
        let (journal, _, _) = self
            .journal
            .append(height, &block.into_entry())
            .await
            .map_err(wal_err("append to the write-ahead log"))?;
        let journal = journal
            .sync(height)
            .await
            .map_err(wal_err("sync the write-ahead log"))?;
        Ok(Self { journal })
    }
}

impl<E: commonware_storage::Context> Wal<E> {
    /// Removes the sections below `height`.
    pub(super) async fn prune(self, height: u64) -> Result<Self, Error> {
        let (journal, _) = self
            .journal
            .prune(height)
            .await
            .map_err(wal_err("prune the write-ahead log"))?;
        Ok(Self { journal })
    }

    /// The lowest height the log still holds.
    #[cfg(test)]
    pub(super) fn oldest(&self) -> Option<u64> {
        self.journal.oldest_section()
    }
}

fn wal_err(op: &'static str) -> impl FnOnce(commonware_storage::journal::Error) -> Error {
    move |source| Error::Wal { op, source }
}
