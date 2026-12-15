//! B3 on the coded stack, from outside the engine: whether a node's storage durably holds a
//! block at the instant the node releases a finalize vote for it (consensus spec B3). Marshal
//! keeps each block it verifies or learns as notarized in its per-epoch cache, a CW prunable
//! archive (`marshal/core/cache.rs`), and `Marshaled` certifies only once that write has synced.
//! The probe reads the runtime's durable bytes directly (`deterministic::Context::logical_blob`,
//! which returns only what a sync made durable), with no hook in the engine:
//! - the archive's index section for the view (CW `archive/prunable/storage.rs`: records of
//!   index, key, value offset and value size, in a paged blob whose pages are followed by a
//!   12-byte CRC record, `runtime/utils/buffer/paged`);
//! - its value section, which must reach the end of the block's value (`journal/segmented/
//!   glob.rs`: values at byte offsets). CW's recovery treats the index as the authority and
//!   drops an index entry whose value bytes are not durable, so both are checked.
//!
//! `reopen` is the check by CW's own code: it opens the cache archives as a restarted node does.

use commonware_coding::ReedSolomon;
use commonware_consensus::marshal::coding::types::StoredCodedBlock;
use commonware_consensus::types::View;
use commonware_cryptography::Sha256;
use commonware_runtime::buffer::paged::CacheRef;
use commonware_runtime::{Clock as _, Error as RuntimeError, Supervisor as _, deterministic};
use commonware_storage::archive::prunable;
use commonware_storage::archive::{Archive as _, Error as ArchiveError, Identifier};
use commonware_storage::translator::TwoCap;
use commonware_storage::{journal::Error as JournalError, metadata::Error as MetadataError};
use commonware_utils::{NZU16, NZUsize};
use core::time::Duration;
use kestrel_consensus::key::ValidatorKey;
use kestrel_node::engine::{CACHE_SECTION, MARSHAL};

use crate::coded::{Block, EPOCH};
use crate::ledger::D;

type StoredBlock = StoredCodedBlock<Block, ReedSolomon<Sha256>, Sha256>;

/// Marshal's prunable cache archives a block is stored in before it is finalized.
const CACHES: [&str; 2] = ["verified", "notarized"];
/// The engine's `prunable_items_per_section` (`CACHE_SECTION`) and the logical page size of
/// its `page_cache`.
const ITEMS_PER_SECTION: u64 = CACHE_SECTION.get();
const PAGE: usize = 1024;
/// A paged blob's physical page: the logical page, then its CRC record.
const PHYSICAL: usize = PAGE + 12;
/// One index record: index (8), key (32), value offset (8), value size (4).
const RECORD: usize = 8 + 32 + 8 + 4;

fn prefix(member: &str, cache: &str) -> String {
    // The member's namespace (`ns.rs`, `ns::generation`), then CW marshal's `{prefix}-cache`
    // (`core/actor.rs`), then `-cache-{epoch}-{name}` (`cache.rs`).
    format!("{member}{MARSHAL}-cache-cache-{EPOCH}-{cache}")
}

/// Whether the synced storage under `member`'s prefix holds `block`, stored at `view`, in one
/// of marshal's caches.
pub fn holds(context: &deterministic::Context, member: &str, view: View, block: &D) -> bool {
    let index = view.get();
    let section = (index / ITEMS_PER_SECTION * ITEMS_PER_SECTION).to_be_bytes();
    CACHES.iter().any(|cache| {
        let prefix = prefix(member, cache);
        let Some(keys) = context.logical_blob(&format!("{prefix}-key"), &section) else {
            return false;
        };
        let Some((offset, size)) = record(&keys, index, block) else {
            return false;
        };
        context
            .logical_blob(&format!("{prefix}-value"), &section)
            .is_some_and(|values| values.len() as u64 >= offset.saturating_add(u64::from(size)))
    })
}

/// The value location of the index record for `key` at `index`, in a paged index blob.
fn record(blob: &[u8], index: u64, key: &D) -> Option<(u64, u32)> {
    let logical: Vec<u8> = blob
        .chunks(PHYSICAL)
        .flat_map(|page| &page[..page.len().min(PAGE)])
        .copied()
        .collect();
    let (records, _) = logical.as_chunks::<RECORD>();
    records.iter().find_map(|r| {
        let (at, rest) = r.split_first_chunk::<8>()?;
        let (k, rest) = rest.split_at(32);
        let (offset, size) = rest.split_first_chunk::<8>()?;
        let size: [u8; 4] = size.try_into().ok()?;
        (*at == index.to_be_bytes() && k == key.as_ref())
            .then(|| (u64::from_be_bytes(*offset), u32::from_be_bytes(size)))
    })
}

/// Whether `node`'s caches, reopened from its storage as a restart reopens them, hold `block`.
/// The node must not be running.
pub async fn reopen(
    context: &deterministic::Context,
    member: &str,
    block: &D,
    first: &ValidatorKey,
) -> bool {
    let mut found = false;
    for cache in CACHES {
        let prefix = prefix(member, cache);
        let config = prunable::Config {
            translator: TwoCap,
            metadata_partition: format!("{prefix}-metadata"),
            key_partition: format!("{prefix}-key"),
            key_page_cache: CacheRef::new(NZU16!(1024), NZUsize!(10)),
            value_partition: format!("{prefix}-value"),
            compression: None,
            codec_config: first.clone(),
            items_per_section: CACHE_SECTION,
            key_write_buffer: NZUsize!(1024 * 1024),
            value_write_buffer: NZUsize!(1024 * 1024),
            replay_buffer: NZUsize!(1024 * 1024),
        };
        // A sync marshal's cache started before the kill runs to completion: CW does not cancel
        // a started sync when its handle is dropped (`marshal/core/cache.rs` `start_sync`;
        // `journal/contiguous/fixed.rs`, `start_sync`), so its blob stays open for that sync's
        // simulated I/O. Retry until it closes, for at most a second.
        let mut tries = 0;
        let archive = loop {
            let opened = prunable::Archive::<TwoCap, _, D, StoredBlock>::init(
                context.child("reopen").with_attribute("cache", cache),
                config.clone(),
            )
            .await;
            match opened {
                Err(ArchiveError::Journal(JournalError::Runtime(
                    RuntimeError::BlobAlreadyOpen(..),
                )))
                | Err(ArchiveError::Metadata(MetadataError::Runtime(
                    RuntimeError::BlobAlreadyOpen(..),
                ))) if tries < 1_000 => {
                    tries += 1;
                    context.sleep(Duration::from_millis(1)).await;
                }
                opened => break opened.expect("reopen marshal cache"),
            }
        };
        found |= matches!(archive.get(Identifier::Key(block)).await, Ok(Some(_)));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Index records read across a page's CRC record; a key at another index does not match.
    #[test]
    fn reads_records_across_pages() {
        let key = |i: u8| D::from([i; 32]);
        let mut logical = Vec::new();
        for i in 0..30u8 {
            logical.extend(u64::from(i).to_be_bytes());
            logical.extend(key(i).as_ref());
            logical.extend((u64::from(i) * 100).to_be_bytes());
            logical.extend(u32::from(i).to_be_bytes());
        }
        let mut blob = Vec::new();
        for page in logical.chunks(PAGE) {
            blob.extend(page);
            blob.extend([0xee; PHYSICAL - PAGE]);
        }
        // Record 19 spans the first page's end (19 * 52 < 1024 < 20 * 52).
        assert_eq!(record(&blob, 19, &key(19)), Some((1900, 19)));
        assert_eq!(record(&blob, 29, &key(29)), Some((2900, 29)));
        assert_eq!(record(&blob, 28, &key(29)), None);
        assert_eq!(record(&blob[..PHYSICAL], 25, &key(25)), None);
    }
}
