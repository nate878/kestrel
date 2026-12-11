//! The coded node's marshal archives, configured as CW's own coding harness configures them
//! (`marshal/mocks/harness.rs`, `CodingHarness::setup_validator_with`).

use commonware_consensus::marshal::Config;
use commonware_cryptography::certificate::Verifier as _;
use std::sync::Arc;

use commonware_runtime::{Supervisor as _, deterministic};
use commonware_storage::archive::immutable;
use commonware_utils::NZU64;
use kestrel_consensus::scheme::Scheme;

use crate::coded::block::{Commit, PayBlock};
use crate::coded::{CodedBlock, Provider, StoredBlock};
use crate::ledger::D;
use commonware_consensus::simplex::types::Finalization;
use commonware_consensus::types::FixedEpocher;
use commonware_parallel::Sequential;

pub type MarshalConfig =
    Config<Provider, FixedEpocher, Sequential, PayBlock, Arc<CodedBlock>, Commit>;
pub type Finalizations =
    immutable::Archive<deterministic::Context, D, Finalization<Scheme, Commit>>;
pub type Blocks = immutable::Archive<deterministic::Context, D, StoredBlock>;

fn archive<C>(prefix: &str, name: &str, config: &MarshalConfig, codec: C) -> immutable::Config<C> {
    let p = format!("{prefix}-{name}");
    immutable::Config {
        metadata_partition: format!("{p}-metadata"),
        freezer_table_partition: format!("{p}-freezer-table"),
        freezer_table_initial_size: 64,
        freezer_table_resize_frequency: 10,
        freezer_table_resize_chunk_size: 10,
        freezer_key_partition: format!("{p}-freezer-key"),
        freezer_key_page_cache: config.page_cache.clone(),
        freezer_value_partition: format!("{p}-freezer-value"),
        freezer_value_target_size: 1024,
        freezer_value_compression: None,
        ordinal_partition: format!("{p}-ordinal"),
        items_per_section: NZU64!(10),
        codec_config: codec,
        replay_buffer: config.replay_buffer,
        freezer_key_write_buffer: config.key_write_buffer,
        freezer_value_write_buffer: config.value_write_buffer,
        ordinal_write_buffer: config.key_write_buffer,
    }
}

/// Opens (or reopens, after a restart) the two archives marshal keeps finalized data in.
pub async fn open(
    context: &deterministic::Context,
    config: &MarshalConfig,
) -> (Finalizations, Blocks) {
    let prefix = &config.partition_prefix;
    let finalizations = immutable::Archive::init(
        context.child("finalizations_by_height"),
        archive(
            prefix,
            "finalizations-by-height",
            config,
            Scheme::certificate_codec_config_unbounded(),
        ),
    )
    .await
    .expect("finalizations archive");
    let blocks = immutable::Archive::init(
        context.child("finalized_blocks"),
        archive(prefix, "finalized-blocks", config, ()),
    )
    .await
    .expect("finalized blocks archive");
    (finalizations, blocks)
}
