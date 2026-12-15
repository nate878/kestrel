//! The retained-block archive: each committed block's header and receipts, by height and digest,
//! for receipt proofs (storage spec R3). A CW prunable archive, with its floor in a CW `Metadata`
//! record beside it, and the state sizes record (Y6.2) pruned with it; its translator and section
//! size are node-local and change no root.

use super::{
    Error,
    block::{header_cfg, receipts_cfg},
    corrupt,
    disk::{IO_BUFFER, PAGE_CACHE_PAGES, PAGE_SIZE, metadata_err},
    sizes::Sizes,
};
use crate::receipts::Receipt;
use commonware_cryptography::sha256::Digest;
use commonware_runtime::buffer::paged::CacheRef;
use commonware_storage::{
    archive::{
        Archive as _, Error as ArchiveError, Identifier, MultiArchive as _,
        prunable::{Archive, Config},
    },
    metadata::{Config as MetadataConfig, Metadata},
    translator::EightCap,
};
use commonware_utils::{NZU16, NZU64, NZUsize, sequence::U64};

/// Heights per archive section (storage spec, Limits). A divisor of the pruning period, so a
/// prune at a period start removes whole sections (R3).
pub(crate) const PRODUCTION_SECTION: u64 = 1 << 16;
#[cfg(not(test))]
pub(super) const SECTION: u64 = PRODUCTION_SECTION;
/// Tests use four, so pruning is exercised without thousands of blocks.
#[cfg(test)]
pub(super) const SECTION: u64 = 4;

/// The section size archives open with in tests: [`SECTION`], unless the memory test, alone in
/// its process, sets [`PRODUCTION_SECTION`] (`handover_memory_tests`).
#[cfg(test)]
pub(super) static TEST_SECTION: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(SECTION);

fn items_per_section() -> core::num::NonZeroU64 {
    #[cfg(test)]
    let section = TEST_SECTION.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(test))]
    let section = SECTION;
    core::num::NonZeroU64::new(section).unwrap_or(NZU64!(SECTION))
}

const FLOOR_KEY: U64 = U64::new(0);
/// The first height the state sizes record held: 0 for a created store, X for a synced one.
const ORIGIN_KEY: U64 = U64::new(1);

/// A committed block as the archive keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retained {
    pub header: Vec<u8>,
    pub receipts: Vec<Receipt>,
}

type Value = (Vec<u8>, Vec<Receipt>);

pub(super) struct BlockArchive<E: commonware_storage::Context> {
    archive: Archive<EightCap, E, Digest, Value>,
    /// f: the lowest height the archive must hold. Raised before CW prunes; never lowered.
    floor: Metadata<E, U64, u64>,
    /// Each committed block's state size (Y6.2), pruned with the archive.
    sizes: Sizes<E>,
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
            compression: crate::state::COMPRESSION,
            codec_config: (header_cfg(), receipts_cfg()),
            items_per_section: items_per_section(),
            key_write_buffer: NZUsize!(IO_BUFFER),
            value_write_buffer: NZUsize!(IO_BUFFER),
            replay_buffer: NZUsize!(IO_BUFFER),
        };
        let archive = Archive::init(context.child("blocks"), cfg)
            .await
            .map_err(archive_err("open the retained-block archive"))?;
        let cfg = MetadataConfig {
            partition: format!("{prefix}-archive-floor"),
            codec_config: (),
        };
        let floor = Metadata::init(context.child("floor"), cfg)
            .await
            .map_err(metadata_err("open the retained-block floor"))?;
        let sizes = Sizes::init(context.child("sizes"), prefix).await?;
        Ok(Self {
            archive,
            floor,
            sizes,
        })
    }

    /// Whether the archive, its floor record and the sizes record are all empty (`create`).
    pub(super) fn is_empty(&self) -> bool {
        self.archive.last_index().is_none()
            && self.floor.get(&FLOOR_KEY).is_none()
            && self.sizes.is_empty()
    }

    /// Records block `height`'s state `size` (G2 step 4, G4 step 3; `Sizes::record`).
    pub(super) async fn record_size(mut self, height: u64, size: u64) -> Result<Self, Error> {
        self.sizes = self.sizes.record(height, size).await?;
        Ok(self)
    }

    /// Replaces the sizes record with one holding only X's `size` (Y5 step 3), its origin X
    /// written first.
    pub(super) async fn start_sizes(
        mut self,
        context: E,
        prefix: &str,
        x: u64,
        size: u64,
    ) -> Result<Self, Error> {
        self = self.set_origin(x).await?;
        self.sizes.destroy().await?;
        self.sizes = Sizes::init_at(context, prefix, x)
            .await?
            .record(x, size)
            .await?;
        Ok(self)
    }

    /// Block `height`'s state size, if the sizes record still holds it.
    pub(super) async fn size_at(&self, height: u64) -> Result<Option<u64>, Error> {
        self.sizes.at(height).await
    }

    /// The heights the sizes record holds.
    pub(super) fn sizes_held(&self) -> core::ops::Range<u64> {
        self.sizes.held()
    }

    /// The sizes record's origin, written and synced (creation: 0; a handover: X).
    pub(super) async fn set_origin(mut self, origin: u64) -> Result<Self, Error> {
        self.floor = self
            .floor
            .put_sync(ORIGIN_KEY, origin)
            .await
            .map_err(metadata_err("write the state sizes record's origin"))?;
        Ok(self)
    }

    /// G4 step 3: the sizes record must reach down to its origin or the archive's floor,
    /// whichever is higher, since pruning removes only below the floor. A record that starts
    /// above it lost heights, which is corruption.
    pub(super) fn check_sizes(&self, floor: u64, h: u64) -> Result<(), Error> {
        let Some(&origin) = self.floor.get(&ORIGIN_KEY) else {
            return Err(Error::Corrupt("no state sizes record origin".into()));
        };
        let held = self.sizes.held();
        if held.start > origin.max(floor) || held.end != h + 1 {
            return Err(Error::Corrupt(format!(
                "the state sizes record holds heights {held:?}, not its origin {origin} or floor {floor} through {h}"
            )));
        }
        Ok(())
    }

    /// The durable floor; `None` only before `create` writes it.
    pub(super) fn floor(&self) -> Option<u64> {
        self.floor.get(&FLOOR_KEY).copied()
    }

    /// Writes and syncs the floor (R3: before CW prunes; creation writes 0).
    pub(super) async fn set_floor(mut self, floor: u64) -> Result<Self, Error> {
        self.floor = self
            .floor
            .put_sync(FLOOR_KEY, floor)
            .await
            .map_err(metadata_err("write the retained-block floor"))?;
        Ok(self)
    }

    /// Writes and syncs block `height` under `digest` (G2 step 4).
    pub(super) async fn put(
        mut self,
        height: u64,
        digest: Digest,
        block: Retained,
    ) -> Result<Self, Error> {
        let value = (block.header, block.receipts);
        self.archive = self
            .archive
            .put_sync(height, digest, &value)
            .await
            .map_err(archive_err("write the retained-block archive"))?;
        Ok(self)
    }

    /// Writes one backfill response's blocks, then syncs them all (Y5 step 2).
    pub(super) async fn put_all(
        mut self,
        blocks: Vec<(u64, Digest, Retained)>,
    ) -> Result<Self, Error> {
        for (height, digest, block) in blocks {
            let value = (block.header, block.receipts);
            self.archive = self
                .archive
                .put(height, digest, &value)
                .await
                .map_err(archive_err("write the retained-block archive"))?;
        }
        self.archive = self
            .archive
            .sync()
            .await
            .map_err(archive_err("sync the retained-block archive"))?;
        Ok(self)
    }

    /// Removes the archive, its floor and the sizes record (Y5 step 2: a run for another X or b).
    pub(super) async fn destroy(self) -> Result<(), Error> {
        self.sizes.destroy().await?;
        self.floor
            .destroy()
            .await
            .map_err(metadata_err("remove the retained-block floor"))?;
        self.archive
            .destroy()
            .await
            .map_err(archive_err("remove the retained-block archive"))
    }

    pub(super) async fn get(&self, height: u64) -> Result<Option<Retained>, Error> {
        let value = self
            .archive
            .get(Identifier::Index(height))
            .await
            .map_err(archive_err("read the retained-block archive"))?;
        Ok(value.map(|(header, receipts)| Retained { header, receipts }))
    }

    /// Whether the entry at `height` is stored under `digest`.
    pub(super) async fn has_at(&self, height: u64, digest: &Digest) -> Result<bool, Error> {
        self.archive
            .has_at(height, digest)
            .await
            .map_err(archive_err("read the retained-block archive"))
    }

    /// The end of the run of held heights that starts at `from`, from CW's in-memory index.
    pub(super) fn held_through(&self, from: u64) -> Option<u64> {
        self.archive.next_gap(from).0
    }

    /// The highest height held.
    pub(super) fn last(&self) -> Option<u64> {
        self.archive.last_index()
    }

    /// The lowest height held.
    pub(super) fn first(&self) -> Option<u64> {
        self.archive.first_index()
    }

    /// Raises the floor to `min` if it is lower, durably, then removes whole sections below it
    /// (R3). Repeating it completes an interrupted prune; the floor never decreases.
    pub(super) async fn prune(mut self, min: u64) -> Result<Self, Error> {
        if self.floor().is_none_or(|floor| floor < min) {
            self = self.set_floor(min).await?;
        }
        self.archive = self
            .archive
            .prune(min)
            .await
            .map_err(archive_err("prune the retained-block archive"))?;
        self.sizes = self.sizes.prune(min).await?;
        Ok(self)
    }
}
