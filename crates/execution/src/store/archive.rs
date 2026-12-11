//! The retained-block archive: each committed block's header and receipts, by height and digest,
//! for receipt proofs (storage spec R3). A CW prunable archive; its translator and section size
//! are node-local and change no root.

use super::{
    Error, HEADER_MAX, HEADER_PREFIX, MAX_RECEIPTS, corrupt,
    disk::{IO_BUFFER, PAGE_CACHE_PAGES, PAGE_SIZE},
};
use crate::receipts::Receipt;
use commonware_codec::RangeCfg;
use commonware_cryptography::sha256::Digest;
use commonware_runtime::buffer::paged::CacheRef;
use commonware_storage::{
    archive::{
        Archive as _, Error as ArchiveError, Identifier,
        prunable::{Archive, Config},
    },
    translator::EightCap,
};
use commonware_utils::{NZU16, NZU64, NZUsize};

/// Heights per archive section: the pruning granularity (storage spec, Limits). Tests use four,
/// so pruning is exercised without thousands of blocks.
#[cfg(not(test))]
const SECTION: u64 = 1_024;
#[cfg(test)]
const SECTION: u64 = 4;

/// A committed block as the archive keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retained {
    pub header: Vec<u8>,
    pub receipts: Vec<Receipt>,
}

type Value = (Vec<u8>, Vec<Receipt>);

pub(super) struct BlockArchive<E: commonware_storage::Context> {
    archive: Archive<EightCap, E, Digest, Value>,
}

fn archive_err(op: &'static str) -> impl FnOnce(ArchiveError) -> Error {
    move |source| {
        if corrupt::archive(&source) {
            Error::Corrupt(format!("{op}: {source}"))
        } else {
            Error::Archive { op, source }
        }
    }
}

impl<E: commonware_storage::Context> BlockArchive<E> {
    pub(super) async fn init(context: E, prefix: &str) -> Result<Self, Error> {
        let cfg = Config {
            translator: EightCap,
            metadata_partition: format!("{prefix}-archive-sections"),
            key_partition: format!("{prefix}-archive-keys"),
            key_page_cache: CacheRef::new(NZU16!(PAGE_SIZE), NZUsize!(PAGE_CACHE_PAGES)),
            value_partition: format!("{prefix}-archive-values"),
            compression: None,
            codec_config: (
                (RangeCfg::new(HEADER_PREFIX..=HEADER_MAX), ()),
                (RangeCfg::new(0..=MAX_RECEIPTS), ()),
            ),
            items_per_section: NZU64!(SECTION),
            key_write_buffer: NZUsize!(IO_BUFFER),
            value_write_buffer: NZUsize!(IO_BUFFER),
            replay_buffer: NZUsize!(IO_BUFFER),
        };
        let archive = Archive::init(context, cfg)
            .await
            .map_err(archive_err("open the retained-block archive"))?;
        Ok(Self { archive })
    }

    /// Writes and syncs block `height` under `digest` (G2 step 4).
    pub(super) async fn put(
        self,
        height: u64,
        digest: Digest,
        block: &Retained,
    ) -> Result<Self, Error> {
        let value = (block.header.clone(), block.receipts.clone());
        let archive = self
            .archive
            .put_sync(height, digest, &value)
            .await
            .map_err(archive_err("write the retained-block archive"))?;
        Ok(Self { archive })
    }

    pub(super) async fn get(&self, height: u64) -> Result<Option<Retained>, Error> {
        let value = self
            .archive
            .get(Identifier::Index(height))
            .await
            .map_err(archive_err("read the retained-block archive"))?;
        Ok(value.map(|(header, receipts)| Retained { header, receipts }))
    }

    /// The highest height held.
    pub(super) fn last(&self) -> Option<u64> {
        self.archive.last_index()
    }

    /// The lowest height held.
    pub(super) fn first(&self) -> Option<u64> {
        self.archive.first_index()
    }

    /// Removes whole sections below `min` (R3).
    pub(super) async fn prune(self, min: u64) -> Result<Self, Error> {
        let archive = self
            .archive
            .prune(min)
            .await
            .map_err(archive_err("prune the retained-block archive"))?;
        Ok(Self { archive })
    }
}
