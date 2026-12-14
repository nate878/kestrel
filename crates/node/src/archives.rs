//! Marshal's finalized archives in the node (decision 0047): CW's prunable archives, pruned to
//! the store's retention b (consensus B4; wallet-trust RT0), and what AP6 reads from them at start.
//!
//! - **Pruning:** every `PRUNE_EVERY`, marshal is asked to prune below b = committed −
//!   `RT0_HEIGHTS`, the store's own rule. Marshal ignores a height above its processed one and
//!   keeps its newest finalization at or below it (CW `marshal/core/mailbox.rs` `prune`).
//! - **Marshal's start (AP6):** CW's floor start (`Start::Floor`) from the newer of the synced
//!   finalization and marshal's newest finalization at or below committed − `max_pending_acks`
//!   ([`floor_height`]). Marshal's durable processed height is at least that (G5), and CW leaves a
//!   floor at or below it as it is (`marshal/core/actor.rs` `apply_floor`): an ordinary restart
//!   resumes from marshal's own position. A floor above it would prune every finalized block
//!   below the floor (`prune_after_floor`), so it is used only when no finalization lies below
//!   that height (Codex 6d round 3). Genesis is marshal's start only when neither exists: a fresh
//!   node.

use crate::block::Block;
use crate::start::{Finalized, PRUNE_EVERY, RT0_HEIGHTS, Running, Stop, floor};
use commonware_coding::ReedSolomon;
use commonware_consensus::marshal::coding::types::{CodedBlock, StoredCodedBlock};
use commonware_consensus::types::Height;
use commonware_cryptography::sha256::Digest;
use commonware_cryptography::{Digested, Digestible as _, Sha256};
use commonware_parallel::Strategy;
use commonware_runtime::buffer::paged::CacheRef;
use commonware_runtime::{Clock, Spawner, Supervisor};
use commonware_storage::archive::{Archive as _, Identifier, prunable};
use commonware_storage::translator::{EightCap, OrderedTranslator};
use commonware_utils::{NZU64, NZUsize};
use core::num::NonZeroU64;
use kestrel_consensus::key::ValidatorKey;
use kestrel_protocol::block::Block as Raw;
use kestrel_protocol::header::HeaderM1;

type Rs = ReedSolomon<Sha256>;
pub(crate) type Coded = CodedBlock<Block, Rs, Sha256>;
pub(crate) type Stored = StoredCodedBlock<Block, Rs, Sha256>;
/// One of marshal's finalized archives.
pub type Archive<E, V> = prunable::Archive<EightCap, E, Digest, V>;

/// The prefix of marshal's partitions.
pub const MARSHAL: &str = "marshal";
/// Marshal's finalized archives: one section per 4,096 heights. Pruned to b, they keep about
/// 72,000 / 4,096 + 2 = 20 sections, two files each (F4), and at most one section beyond b.
pub const FINALIZED_SECTION: NonZeroU64 = NZU64!(4_096);

/// Opens one of marshal's finalized archives (CW's coding harness's prunable layout, with
/// `FINALIZED_SECTION`), as a child of `context` with `label`, under partitions named for `name`.
pub(crate) async fn open<E, V>(
    context: &E,
    (label, name): (&'static str, &str),
    page_cache: &CacheRef,
    codec: V::Cfg,
) -> Result<Archive<E, V>, Stop>
where
    E: commonware_storage::Context + Supervisor,
    V: commonware_codec::Codec + Send + Sync + 'static,
{
    let p = format!("{MARSHAL}-{name}");
    let buffer = NZUsize!(1024 * 1024);
    prunable::Archive::init(
        context.child(label),
        prunable::Config {
            translator: EightCap,
            metadata_partition: format!("{p}-metadata"),
            key_partition: format!("{p}-key"),
            key_page_cache: page_cache.clone(),
            value_partition: format!("{p}-value"),
            compression: None,
            codec_config: codec,
            items_per_section: FINALIZED_SECTION,
            key_write_buffer: buffer,
            value_write_buffer: buffer,
            replay_buffer: buffer,
        },
    )
    .await
    .map_err(|e| Stop::Corrupt(format!("marshal's {name} archive: {e}")))
}

/// Marshal's newest archived finalization at or below `height` (any height for `u64::MAX`).
pub(crate) async fn newest_at_or_below<E>(
    archive: &Archive<E, Finalized>,
    height: u64,
) -> Result<Option<Finalized>, Stop>
where
    E: commonware_storage::Context,
{
    let newest = archive
        .ranges()
        .filter_map(|(start, end)| (start <= height).then_some(end.min(height)))
        .max();
    let Some(index) = newest else {
        return Ok(None);
    };
    archive
        .get(Identifier::Index(index))
        .await
        .map_err(|e| Stop::Corrupt(format!("marshal's finalization {index}: {e}")))?
        .map(Some)
        .ok_or_else(|| Stop::Corrupt(format!("marshal's finalization {index} is missing")))
}

/// Marshal's floor finalization: its newest at or below `committed` − `max_pending_acks`, which
/// is at or below its durable processed height (G5), else its newest at or below `committed`.
pub(crate) async fn floor_height<E>(
    archive: &Archive<E, Finalized>,
    committed: u64,
    max_pending_acks: u64,
) -> Result<Option<Finalized>, Stop>
where
    E: commonware_storage::Context,
{
    match newest_at_or_below(archive, committed.saturating_sub(max_pending_acks)).await? {
        Some(finalization) => Ok(Some(finalization)),
        None => newest_at_or_below(archive, committed).await,
    }
}

/// AP6's starts: (marshal's floor, Simplex's floor). Marshal's is the newer of `synced` and
/// [`floor_height`]'s; Simplex's the newer of `synced` and
/// marshal's newest. `None` for both only on a fresh node, which starts from genesis.
pub(crate) fn starts(
    committed: Option<Finalized>,
    newest: Option<Finalized>,
    synced: Option<Finalized>,
) -> (Option<Finalized>, Option<Finalized>) {
    (floor(committed, synced.clone()), floor(newest, synced))
}

/// Genesis, coded as a fresh node's marshal start and Simplex floor: marshal's own height-0
/// block when it holds one (its start must equal it), else the store's retained genesis header.
pub(crate) async fn genesis_block<E, T, St>(
    running: &Running<E, T, St>,
    blocks: &Archive<E, Stored>,
    first_member: &ValidatorKey,
) -> Result<Coded, Stop>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    St: Strategy,
{
    let block = match blocks
        .get(Identifier::Index(0))
        .await
        .map_err(|e| Stop::Corrupt(format!("marshal's genesis block: {e}")))?
    {
        Some(stored) => stored.inner().clone(),
        None => {
            let shared = running.store.shared();
            let slot = shared.read().await;
            let store = slot
                .as_ref()
                .ok_or_else(|| Stop::Corrupt("the store is gone".into()))?;
            let retained = store
                .retained(0)
                .await
                .map_err(Stop::Store)?
                .ok_or_else(|| Stop::Corrupt("a fresh node's store lacks genesis".into()))?;
            let header = HeaderM1::decode(&retained.header)
                .map_err(|e| Stop::Corrupt(format!("the genesis header: {e:?}")))?;
            let raw = Raw {
                header,
                context: Vec::new(),
                txs: Vec::new(),
            };
            let bytes = raw
                .encode()
                .map_err(|e| Stop::Corrupt(format!("the genesis block: {e:?}")))?;
            Block::genesis(&bytes, first_member)
                .map_err(|e| Stop::Corrupt(format!("the genesis block: {e:?}")))?
        }
    };
    if block.header().height != 0 {
        return Err(Stop::Corrupt(
            "marshal's height-0 block is not genesis".into(),
        ));
    }
    let commitment = block.genesis_commitment(first_member);
    let digest = block.digest();
    Ok(Coded::precomputed(
        Digested::precomputed(block, digest),
        commitment,
    ))
}

/// B4's pruning, on the store's schedule: every `PRUNE_EVERY`, asks `prune` for b = `committed()`
/// − `RT0_HEIGHTS`, once b is above 0. Runs until its task is aborted.
pub(crate) async fn prune_marshal(
    clock: impl Clock,
    committed: impl Fn() -> u64,
    mut prune: impl FnMut(Height),
) {
    loop {
        clock.sleep(PRUNE_EVERY).await;
        let b = committed().saturating_sub(RT0_HEIGHTS);
        if b > 0 {
            prune(Height::new(b));
        }
    }
}

#[cfg(test)]
#[path = "archives_tests.rs"]
mod tests;
