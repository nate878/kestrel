//! The storage boundary record (G2) and the write-ahead log of the finalized block being
//! committed (G2 step 1).

use super::{
    Error, Header, MAX_ENTRY_BYTES, Retained,
    block::{Block, Entry, Kind, SYNCED, entry_cfg, logged},
    corrupt, decode_header,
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
            .map_err(metadata_err("open the boundary record"))?;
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
            .map_err(metadata_err("write the boundary record"))?;
        Ok(Self { metadata })
    }
}

/// Node-local tuning.
pub(crate) const PAGE_SIZE: u16 = 4_096;
pub(super) const PAGE_CACHE_PAGES: usize = 256;
pub(super) const IO_BUFFER: usize = 1 << 16;

/// The most entries the WAL holds at restart: the boundary's parent, the boundary, and either
/// one finalized block above it whose commit had not reached its boundary record or one below
/// the parent that a stop kept from being pruned (storage Limits, G4).
pub(crate) const MAX_REPLAY_BLOCKS: usize = 3;

/// The write-ahead log: one CW segmented journal section per block height.
pub(super) struct Wal<E: commonware_storage::Context> {
    journal: Journal<E, Entry>,
}

/// A WAL entry as `open` reads it: its header, decoded and at its section's height, and a
/// synced entry's finalization (empty for kind 0), without its changes and receipts.
pub(super) struct Logged {
    pub offset: u64,
    pub kind: Kind,
    pub header: Header,
    pub finalization: Vec<u8>,
}

/// What `Wal::init` found around the boundary, without holding any block whole.
pub(super) struct Replay {
    /// The entries at the boundary's parent and at the boundary.
    pub parent: Option<Logged>,
    pub tip: Option<Logged>,
    /// A block one above the boundary, whose commit stopped before its boundary record (G4
    /// step 5).
    pub next: Option<Header>,
}

fn journal_cfg(prefix: &str) -> JournalConfig<super::block::EntryCfg> {
    JournalConfig {
        partition: partition(prefix),
        compression: crate::state::COMPRESSION,
        codec_config: entry_cfg(),
        page_cache: CacheRef::new(NZU16!(PAGE_SIZE), NZUsize!(PAGE_CACHE_PAGES)),
        write_buffer: NZUsize!(IO_BUFFER),
        replay_buffer: NZUsize!(IO_BUFFER),
    }
}

impl<E: commonware_storage::Context> Wal<E> {
    /// Opens the log, which drops a torn tail, and finds the entries at `boundary` − 1,
    /// `boundary` and `boundary` + 1; an older one is left from a prune a stop cut short. A
    /// complete frame that does not decode is corruption, as is an entry of another kind, a
    /// synced entry with changes, without a finalization of its block or above `boundary`, a
    /// finalized block's entry with a finalization, an entry above `boundary` + 1, two entries
    /// at one height, or more than [`MAX_REPLAY_BLOCKS`] entries (G4).
    pub(super) async fn init(
        context: E,
        prefix: &str,
        boundary: u64,
    ) -> Result<(Self, Replay), Error> {
        let mut recovery =
            Journal::<E, Entry>::init(context, journal_cfg(prefix), ReadOptions::default())
                .await
                .map_err(wal_err("open the write-ahead log"))?;
        let mut replay = Replay {
            parent: None,
            tip: None,
            next: None,
        };
        let (mut frames, mut last) = (0, None);
        while let Some(item) = recovery.next().await {
            let (section, offset, size, entry) =
                item.map_err(wal_err("replay the write-ahead log"))?;
            // The commit's bound (G2 step 1); the WAL is uncompressed, so `size` is the entry's.
            if size as usize > MAX_ENTRY_BYTES {
                return Err(Error::Corrupt(format!(
                    "WAL section {section} holds a {size}-byte entry, over MAX_ENTRY_BYTES"
                )));
            }
            frames += 1;
            if frames > MAX_REPLAY_BLOCKS {
                return Err(Error::Corrupt(format!(
                    "the write-ahead log holds more than {MAX_REPLAY_BLOCKS} entries"
                )));
            }
            if last.replace(section) == Some(section) {
                return Err(Error::Corrupt(format!(
                    "the write-ahead log holds two entries at height {section}"
                )));
            }
            let (kind, block, finalization) = logged(entry)
                .map_err(|what| Error::Corrupt(format!("WAL section {section}: {what}")))?;
            let header = decode_header(&block.header)
                .map_err(|r| Error::Corrupt(format!("WAL section {section}: {r:?}")))?;
            if header.height != section {
                return Err(Error::Corrupt(format!(
                    "WAL section {section} holds a block at height {}",
                    header.height
                )));
            }
            if kind == Kind::Synced && frames > 1 {
                // The handover writes it into an empty WAL (Y5 step 4).
                return Err(Error::Corrupt(format!(
                    "the synced boundary entry at height {section} is not the write-ahead log's oldest"
                )));
            }
            if kind == Kind::Synced && section > boundary {
                return Err(Error::Corrupt(format!(
                    "a synced boundary entry at height {section} is above the boundary {boundary}; it is never executed"
                )));
            }
            let found = Logged {
                offset,
                kind,
                header,
                finalization,
            };
            if section == boundary {
                replay.tip = Some(found);
            } else if Some(section) == boundary.checked_sub(1) {
                replay.parent = Some(found);
            } else if Some(section) == boundary.checked_add(1) {
                replay.next = Some(found.header);
            } else if section > boundary {
                return Err(Error::Corrupt(format!(
                    "the write-ahead log holds a block at height {section}; no commit writes one past {}",
                    boundary.saturating_add(1)
                )));
            }
        }
        let journal = recovery
            .finish()
            .map_err(wal_err("finish replaying the write-ahead log"))?;
        Ok((Self { journal }, replay))
    }

    /// Removes every section above `height` and returns the log through it (G4 step 5). CW's
    /// `init_at_most` removes the later sections unread and returns once the removal is done.
    pub(super) async fn remove_above(
        self,
        context: E,
        prefix: &str,
        height: u64,
    ) -> Result<Self, Error> {
        let end = self
            .journal
            .size(height)
            .map_err(wal_err("size the write-ahead log"))?;
        drop(self);
        let journal = Journal::<E, Entry>::init_at_most(context, journal_cfg(prefix), height, end)
            .await
            .map_err(wal_err("remove the write-ahead log's uncommitted block"))?;
        Ok(Self { journal })
    }

    /// Reads the entry at `section` and `offset`: its kind and block.
    pub(super) async fn get(&self, section: u64, offset: u64) -> Result<(Kind, Block), Error> {
        let entry = self
            .journal
            .get(section, offset)
            .await
            .map_err(wal_err("read the write-ahead log"))?;
        let (kind, block, _) = logged(entry)
            .map_err(|what| Error::Corrupt(format!("WAL section {section}: {what}")))?;
        Ok((kind, block))
    }

    /// Appends `block` at `height` and syncs it (G2 step 1).
    pub(super) async fn append(self, height: u64, block: Block) -> Result<Self, Error> {
        self.append_entry(height, block.into_entry()).await
    }

    async fn append_entry(self, height: u64, entry: Entry) -> Result<Self, Error> {
        let (journal, _, _) = self
            .journal
            .append(height, &entry)
            .await
            .map_err(wal_err("append to the write-ahead log"))?;
        let journal = journal
            .sync(height)
            .await
            .map_err(wal_err("sync the write-ahead log"))?;
        Ok(Self { journal })
    }

    /// Appends X's synced boundary entry at `height` and syncs it (Y5 step 4): kind 1, its
    /// header and receipts, no changes, and X's finalization. It is never executed or
    /// re-applied (G4).
    pub(super) async fn append_synced(
        self,
        height: u64,
        block: Retained,
        finalization: Vec<u8>,
    ) -> Result<Self, Error> {
        let entry = (
            SYNCED,
            block.header,
            Default::default(),
            block.receipts,
            finalization,
        );
        self.append_entry(height, entry).await
    }

    /// Appends an entry of any kind, as a damaged or foreign log would hold (tests only).
    #[cfg(test)]
    pub(super) async fn append_raw(
        self,
        height: u64,
        kind: u8,
        block: Block,
        finalization: Vec<u8>,
    ) -> Result<Self, Error> {
        let entry = (
            kind,
            block.header,
            block.changes,
            block.receipts,
            finalization,
        );
        self.append_entry(height, entry).await
    }

    /// Removes the whole log unread (Y5 step 4): what an earlier handover attempt left is never
    /// decoded, so a damaged frame in it cannot stop a retry. As in CW's own `destroy`, a
    /// missing partition is already removed.
    pub(super) async fn remove(context: &E, prefix: &str) -> Result<(), Error> {
        match context.remove(&partition(prefix), None).await {
            Ok(()) | Err(commonware_runtime::Error::PartitionMissing(_)) => Ok(()),
            Err(e) => Err(wal_err("remove the write-ahead log")(e.into())),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.journal.is_empty()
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

    /// The lowest and highest heights the log holds.
    #[cfg(test)]
    pub(super) fn oldest(&self) -> Option<u64> {
        self.journal.oldest_section()
    }

    #[cfg(test)]
    pub(super) fn newest(&self) -> Option<u64> {
        self.journal.newest_section()
    }
}

/// A WAL error; explicit corruption becomes [`Error::Corrupt`] (G4).
fn partition(prefix: &str) -> String {
    format!("{prefix}-wal")
}

fn wal_err(op: &'static str) -> impl FnOnce(commonware_storage::journal::Error) -> Error {
    move |source| {
        if corrupt::journal(&source) {
            Error::Corrupt(format!("{op}: {source}"))
        } else {
            Error::Wal { op, source }
        }
    }
}

/// A boundary record error; explicit corruption becomes [`Error::Corrupt`] (G4).
pub(super) fn metadata_err(
    op: &'static str,
) -> impl FnOnce(commonware_storage::metadata::Error) -> Error {
    move |source| {
        if corrupt::metadata(&source) {
            Error::Corrupt(format!("{op}: {source}"))
        } else {
            Error::Metadata { op, source }
        }
    }
}
