//! The state sizes record (storage Y6.2; owner, 2026-12-15): for each committed height, the
//! number of operations in the state's log once that block committed. A CW fixed journal whose
//! position is the height. Each block's commit ends with a QMDB commit operation, so every size
//! here is a commit boundary of this member's own state: a peer's sync request is served only
//! for one of them, and any error serving it is then the member's own.
//!
//! G2 step 4 appends each block's size after its archive entry; G4 step 3 checks the tip's or
//! appends it; a synced store starts at X (Y5 step 3); it is pruned with the archive (R3).

use super::{
    Error, corrupt,
    disk::{IO_BUFFER, PAGE_CACHE_PAGES, PAGE_SIZE},
};
use commonware_runtime::buffer::paged::CacheRef;
use commonware_storage::journal::{
    Error as JournalError,
    contiguous::{
        Contiguous as _,
        fixed::{Config, Journal},
    },
};
use commonware_utils::{NZU16, NZU64, NZUsize};

/// Heights per blob, as the history journal's nodes (storage Limits). Tests use four, so a
/// blob boundary is crossed in a short chain.
#[cfg(not(test))]
const ITEMS_PER_BLOB: u64 = 1 << 16;
#[cfg(test)]
const ITEMS_PER_BLOB: u64 = 4;

fn err(op: &'static str) -> impl FnOnce(JournalError) -> Error {
    move |source| {
        if corrupt::journal(&source) {
            Error::Corrupt(format!("{op}: {source}"))
        } else {
            Error::Wal { op, source }
        }
    }
}

fn config(prefix: &str) -> Config {
    Config {
        partition: format!("{prefix}-state-sizes"),
        items_per_blob: NZU64!(ITEMS_PER_BLOB),
        page_cache: CacheRef::new(NZU16!(PAGE_SIZE), NZUsize!(PAGE_CACHE_PAGES)),
        write_buffer: NZUsize!(IO_BUFFER),
        replay_buffer: NZUsize!(IO_BUFFER),
    }
}

pub(super) struct Sizes<E: commonware_storage::Context> {
    journal: Journal<E, u64>,
}

impl<E: commonware_storage::Context> Sizes<E> {
    pub(super) async fn init(context: E, prefix: &str) -> Result<Self, Error> {
        let journal = Journal::init(context, config(prefix))
            .await
            .map_err(err("open the state sizes record"))?;
        Ok(Self { journal })
    }

    /// A record that starts at `height`, X's, with nothing below it (Y5 step 3).
    pub(super) async fn init_at(context: E, prefix: &str, height: u64) -> Result<Self, Error> {
        let journal = Journal::init_at_size(context, config(prefix), height)
            .await
            .map_err(err("start the state sizes record at X"))?;
        Ok(Self { journal })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.journal.size() == 0
    }

    /// Records block `height`'s `size`, synced: appended when the record ends just below it,
    /// checked when a stop came after it was written (G4). Anything else is corruption.
    pub(super) async fn record(mut self, height: u64, size: u64) -> Result<Self, Error> {
        let held = self.journal.size();
        if held == height {
            let (journal, _) = self
                .journal
                .append(&size)
                .await
                .map_err(err("append to the state sizes record"))?;
            self.journal = journal
                .sync()
                .await
                .map_err(err("sync the state sizes record"))?;
        } else if held != height + 1 || self.at(height).await? != Some(size) {
            return Err(Error::Corrupt(format!(
                "the state sizes record holds {held} heights and does not match block {height}'s {size} operations"
            )));
        }
        Ok(self)
    }

    /// Block `height`'s size, if the record still holds it.
    pub(super) async fn at(&self, height: u64) -> Result<Option<u64>, Error> {
        if !self.journal.bounds().contains(&height) {
            return Ok(None);
        }
        self.journal
            .read(height)
            .await
            .map(Some)
            .map_err(err("read the state sizes record"))
    }

    /// The heights the record holds.
    pub(super) fn held(&self) -> core::ops::Range<u64> {
        self.journal.bounds()
    }

    /// Prunes below `min` (R3), in whole blobs.
    pub(super) async fn prune(mut self, min: u64) -> Result<Self, Error> {
        let (journal, _) = self
            .journal
            .prune(min)
            .await
            .map_err(err("prune the state sizes record"))?;
        self.journal = journal;
        Ok(self)
    }

    pub(super) async fn destroy(self) -> Result<(), Error> {
        self.journal
            .destroy()
            .await
            .map_err(err("remove the state sizes record"))
    }
}
