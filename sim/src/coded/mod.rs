//! The coded runs (PR 5c): Commonware's real coding marshal under Simplex. Blocks are built by
//! a dummy-payload application at the design's size and pace, erasure-coded and spread as
//! shards by CW's shard engine, stored and repaired by CW's marshal, and certified through
//! CW's `Marshaled` (consensus spec B1–B4). The mock-application runs (`node.rs`) stay for the
//! safety tests.

pub mod app;
pub mod block;
pub mod certify;
pub mod durable;
pub mod exec;
pub mod gate;
pub mod node;
pub mod retransmit;
pub mod run;
pub mod votes;

pub mod store;

use commonware_consensus::marshal::coding::types::{self, StoredCodedBlock};
use commonware_consensus::types::Epoch;
use commonware_cryptography::Sha256;
use commonware_cryptography::certificate::ConstantProvider;
use commonware_utils::NZU16;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use block::{PayBlock, Rs};

/// Coded runs use one epoch: epoch 0, which CW's `FixedEpocher` assigns every height to.
pub const EPOCH: Epoch = Epoch::zero();

/// Genesis is not coded (CW's coding harness: one data shard, one extra).
pub const GENESIS_CODING: commonware_coding::Config = commonware_coding::Config {
    minimum_shards: NZU16!(1),
    extra_shards: NZU16!(1),
};

pub type CodedBlock = types::CodedBlock<PayBlock, Rs, Sha256>;
pub type StoredBlock = StoredCodedBlock<PayBlock, Rs, Sha256>;
pub type Variant =
    commonware_consensus::marshal::coding::Coding<PayBlock, Rs, Sha256, ValidatorKey>;
pub type Provider = ConstantProvider<Scheme, Epoch>;
