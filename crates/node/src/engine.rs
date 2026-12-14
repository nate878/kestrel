//! The validator's consensus engine: CW's coded marshal with its p2p resolver, CW's shard engine,
//! CW's `Marshaled` around Kestrel's [`App`], and Simplex, wired as CW's coding harness wires them
//! (`marshal/mocks/harness.rs`) and as the sim's coded node did. Kestrel adds:
//! - K3's two sources (decision 0041, D-1; decision 0043): [`OwnVotes`] on the vote sender and
//!   [`OwnReported`] on the reporter, both raising `Running`'s cell;
//! - the voter's partition, `kestrel_signer::journal_partition(chain_id, 0)` (requirement 9);
//! - AP6's start: Simplex's floor is [`floor`] of marshal's newest archived finalization and the
//!   synced entry's; marshal starts from the synced finalization while the store holds it, else
//!   from genesis;
//! - O-C6's pinned leader configuration ([`pinned_elector`]), epoch 0 under `FixedEpocher` with
//!   L = 2⁶³ (decision 0033), `ForwardPolicy::Disabled`;
//! - C1's frame limits on the five consensus channels ([`Framed`]);
//! - marshal's archive sections sized for F4's descriptor budget (decision 0047).

use crate::app::{App, Shared};
use crate::block::{Block, Commit};
use crate::channels::{Framed, Limits};
use crate::clock::Pause;
use crate::own_votes::{OwnReported, OwnVotes};
use crate::start::{Finalized, Running, Stop, floor};
use commonware_coding::ReedSolomon;
use commonware_consensus::marshal::coding::types::{CodedBlock, StoredCodedBlock};
use commonware_consensus::marshal::coding::{Coding, Marshaled, MarshaledConfig, shards};
use commonware_consensus::marshal::core::Actor;
use commonware_consensus::marshal::resolver::p2p as resolver;
use commonware_consensus::marshal::{self, Start};
use commonware_consensus::simplex::Engine;
use commonware_consensus::simplex::config::{self, ForwardPolicy, SkipBudget, SkipPolicy};
use commonware_consensus::simplex::elector::RoundRobin;
use commonware_consensus::types::{Epoch, FixedEpocher, ViewDelta};
use commonware_cryptography::certificate::{ConstantProvider, Membership, Scheme as _};
use commonware_cryptography::{Committable as _, Digested, Digestible as _, Sha256};
use commonware_p2p::{Blocker, Provider as Peers, Receiver, Sender};
use commonware_parallel::{Sequential, Strategy};
use commonware_runtime::buffer::paged::CacheRef;
use commonware_runtime::{Clock, Handle, Metrics, Spawner, Storage, Supervisor};
use commonware_storage::archive::{Archive as _, Identifier, immutable};
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::{NZDuration, NZU16, NZU64, NZUsize};
use core::num::NonZeroU64;
use core::time::Duration;
use futures::FutureExt as _;
use futures::future;
use kestrel_consensus::committee::MAX_ADMITTED;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;
use kestrel_crypto::composite::CompositeSigningKey;
use kestrel_protocol::block::Block as Raw;
use kestrel_protocol::genesis::Genesis;
use kestrel_protocol::header::HeaderM1;
use rand_core::CryptoRng;
use std::sync::Arc;

type Rs = ReedSolomon<Sha256>;
/// Marshal's coding variant over Kestrel's blocks.
pub type Variant = Coding<Block, Rs, Sha256, ValidatorKey>;
/// The one epoch's scheme (decision 0033: epoch 0 in M1).
pub type Provider = ConstantProvider<Scheme, Epoch>;
/// O-C6's elector.
pub type Elector = RoundRobin<Sha256>;
type Coded = CodedBlock<Block, Rs, Sha256>;
type Stored = StoredCodedBlock<Block, Rs, Sha256>;

/// M1 runs epoch 0 only (decision 0033).
pub const EPOCH: Epoch = Epoch::zero();
/// L = 2⁶³: every height is in epoch 0 (decision 0033).
pub const EPOCH_LENGTH: NonZeroU64 = NZU64!(1 << 63);
/// The prefix of marshal's partitions.
pub const MARSHAL: &str = "marshal";
/// Marshal's finalized archives: one section per 65,536 heights, as the store's archive (F4;
/// decision 0047).
pub const FINALIZED_SECTION: NonZeroU64 = NZU64!(65_536);
/// Marshal's view-indexed cache: one section per 256 views, so a stall of F6's measured depth
/// (1,378 blocks above the last finalization, so at least as many views) keeps about six sections
/// per archive open (decision 0047).
pub const CACHE_SECTION: NonZeroU64 = NZU64!(256);
/// The freezer's value sections: 1 GiB, about a thousand maximum blocks (decision 0047).
pub const FREEZER_VALUE_TARGET: u64 = 1 << 30;
/// Marshal's `max_pending_acks` (storage G5; decision 0034).
pub const MAX_PENDING_ACKS: usize = 4;

/// O-C6's leader configuration: round robin with rotating terms (term length 1, no stall
/// timeout, no optimistic views). `Marshaled` answers a handoff only at an epoch boundary,
/// which M1's single epoch never reaches.
pub fn pinned_elector() -> Elector {
    RoundRobin::default()
}

/// Local timeouts (O-C6, "tuned from T8–T11"; not consensus rules).
#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    pub leader: Duration,
    pub certification: Duration,
    pub retry: Duration,
    /// CW's skip policy timeout; `None` disables skipping.
    pub skip: Option<Duration>,
    pub fetch: Duration,
    pub fetch_retry: Duration,
}

impl Timeouts {
    /// The loaded runs' values (O-C6): 1 s leader, 1.5 s certification, skip after 10 s.
    pub const HOME: Self = Self {
        leader: Duration::from_millis(1_000),
        certification: Duration::from_millis(1_500),
        retry: Duration::from_millis(2_000),
        skip: Some(Duration::from_secs(10)),
        fetch: Duration::from_secs(1),
        fetch_retry: Duration::from_millis(250),
    };
}

/// The five consensus channels, registered for the genesis committee (PS1), with the network's
/// peer provider and blocker.
pub struct Network<S, R, P, B> {
    pub votes: (S, R),
    pub certificates: (S, R),
    pub resolver: (S, R),
    pub backfill: (S, R),
    pub shards: (S, R),
    pub peers: P,
    pub blocker: B,
}

/// What the engine runs with, beyond `Running`.
pub struct Config<C: Clock + Supervisor> {
    /// The genesis body's bytes (`start::Config::genesis`).
    pub genesis: Vec<u8>,
    /// The node's admission, which the transaction channel (PR 7) and the sim share.
    pub admission: Shared<C, ValidatorKey>,
    pub timeouts: Timeouts,
}

/// Starts the engine for a voter whose start returned `running` and K1's `key`. The returned
/// handle resolves with the `Stop` that ends it: a store error in delivery, or consensus ending.
/// Everything runs under one task of `context`, so aborting it stops them all.
pub async fn engine<E, T, St, S, R, P, B>(
    context: E,
    running: &Running<E, T, St>,
    key: Box<CompositeSigningKey>,
    config: Config<E>,
    network: Network<S, R, P, B>,
) -> Result<Handle<Stop>, Stop>
where
    E: commonware_storage::Context
        + Spawner
        + Supervisor
        + Clock
        + Storage
        + Metrics
        + CryptoRng
        + Send
        + Sync
        + 'static,
    T: OrderedTranslator,
    St: Strategy,
    S: Sender<PublicKey = ValidatorKey>,
    R: Receiver<PublicKey = ValidatorKey>,
    P: Peers<PublicKey = ValidatorKey>,
    B: Blocker<PublicKey = ValidatorKey>,
{
    // The committee must be the chain's `start` checked the stores against (D2).
    let expected = kestrel_protocol::genesis::chain_id(&config.genesis);
    if expected != running.chain_id {
        return Err(Stop::OtherChain {
            stored: running.chain_id,
            expected,
        });
    }
    let genesis = Genesis::decode(&config.genesis).map_err(|e| Stop::Genesis(format!("{e:?}")))?;
    let committee =
        kestrel_execution::genesis::admit(&genesis).map_err(|e| Stop::Genesis(format!("{e:?}")))?;
    let first_member = committee
        .committee()
        .members()
        .first()
        .map(|m| m.key.clone())
        .ok_or_else(|| Stop::Genesis("the committee is empty".into()))?;
    let public: ValidatorKey = key.public_key().into();
    let scheme = Scheme::new(&running.chain_id, &committee, *key)
        .map_err(|e| Stop::Genesis(format!("the vote key: {e}")))?;
    let Some(Membership::Signer(me)) = scheme.me() else {
        return Err(Stop::Genesis(
            "this node's vote key is not in the genesis committee".into(),
        ));
    };
    let provider = Provider::new(scheme.clone());
    let limits = Limits::compute(&first_member);
    let page_cache = CacheRef::new(NZU16!(1024), NZUsize!(10));
    let marshal_config = |start| marshal::Config {
        provider: provider.clone(),
        epocher: FixedEpocher::new(EPOCH_LENGTH),
        start,
        partition_prefix: MARSHAL.into(),
        mailbox_size: NZUsize!(1024),
        view_retention: ViewDelta::new(10),
        max_repair: NZUsize!(10),
        max_pending_acks: NZUsize!(MAX_PENDING_ACKS),
        block_codec_config: first_member.clone(),
        prunable_items_per_section: CACHE_SECTION,
        replay_buffer: NZUsize!(1024 * 1024),
        key_write_buffer: NZUsize!(1024 * 1024),
        value_write_buffer: NZUsize!(1024 * 1024),
        page_cache: page_cache.clone(),
        strategy: Sequential,
    };

    // Marshal's archives, and AP6's inputs from them.
    let finalizations = open(
        &context,
        ("finalizations_by_height", "finalizations-by-height"),
        &page_cache,
        MAX_ADMITTED,
    )
    .await?;
    let blocks: Archive<E, Stored> = open(
        &context,
        ("finalized_blocks", "finalized-blocks"),
        &page_cache,
        first_member.clone(),
    )
    .await?;
    let newest = newest_finalization(&finalizations).await?;
    // Marshal starts from the synced finalization while the store holds it, else from genesis,
    // whose commitment is also Simplex's floor when neither marshal nor the store holds a
    // finalization (AP6).
    let (start, genesis) = match &running.synced {
        Some(synced) => (Start::Floor(synced.clone()), None),
        None => {
            let block = Arc::new(genesis_block(running, &blocks, &first_member).await?);
            (Start::Genesis(block.clone()), Some(block))
        }
    };
    let simplex_floor = match (floor(newest, running.synced.clone()), genesis) {
        (Some(finalization), _) => config::Floor::Finalized(finalization),
        (None, Some(block)) => config::Floor::Genesis(block.commitment()),
        // `floor` returns the synced finalization whenever there is one.
        (None, None) => return Err(Stop::Corrupt("no floor for Simplex".into())),
    };
    let marshal_config = marshal_config(start);
    let shard_codec = first_member.clone();

    let store = running.store.clone();
    let admission = config.admission;
    let cell = running.cell.clone();
    let partition = kestrel_signer::journal_partition(&running.chain_id.0, 0);
    let timeouts = config.timeouts;
    let Network {
        votes,
        certificates,
        resolver: votes_resolver,
        backfill,
        shards: shard_net,
        peers,
        blocker,
    } = network;
    let framed = |(s, r): (S, R), limit| (s, Framed::new(r, limit));
    let (votes, certificates, votes_resolver, backfill, shard_net) = (
        framed(votes, limits.votes),
        framed(certificates, limits.certificates),
        framed(votes_resolver, limits.resolver),
        framed(backfill, limits.backfill),
        framed(shard_net, limits.shards),
    );

    // Every component is a child of this task, so aborting its handle aborts them all. Store
    // requests already sent run to completion under the store writer's context (AP3).
    let task = context.child("engine").spawn(move |context| async move {
        let pause = Pause::watch(context.child("pause"));
        let (app, delivery) = App::new(context.child("app"), store, admission, pause);
        let resolver = resolver::init(
            context.child("resolver"),
            resolver::Config {
                public_key: public,
                peer_provider: peers.clone(),
                blocker: blocker.clone(),
                mailbox_size: marshal_config.mailbox_size,
                fetch_timeout: NZDuration!(timeouts.fetch),
                fetch_retry_delay: timeouts.fetch_retry,
                priority_requests: false,
                priority_responses: false,
            },
            backfill,
        );
        let (shard_engine, shard_mailbox) = shards::Engine::new(
            context.child("shards"),
            shards::Config {
                scheme_provider: provider.clone(),
                blocker: blocker.clone(),
                block_codec_config: shard_codec,
                strategy: Sequential,
                mailbox_size: NZUsize!(1024),
                peer_buffer_size: NZUsize!(64),
                records: NZUsize!(64),
                peer_provider: peers,
            },
        );
        let shards = shard_engine.start(shard_net);
        let (actor, marshal, _) = Actor::<_, Variant, _, _, _, _, _, _>::init(
            context.child("marshal"),
            finalizations,
            blocks,
            marshal_config,
        )
        .await;
        let marshal_task = actor.start(app.clone(), shard_mailbox.clone(), resolver);
        let marshaled = Marshaled::new(
            context.child("marshaled"),
            MarshaledConfig {
                application: app,
                marshal,
                shards: shard_mailbox,
                scheme_provider: provider,
                strategy: Sequential,
                epocher: FixedEpocher::new(EPOCH_LENGTH),
            },
        );
        let reporter = OwnReported::new(marshaled.clone(), me, cell.clone());
        let engine = Engine::new(
            context.child("simplex"),
            config::Config {
                scheme,
                elector: pinned_elector(),
                blocker,
                automaton: marshaled.clone(),
                relay: marshaled,
                reporter,
                strategy: Sequential,
                partition,
                mailbox_size: NZUsize!(1024),
                epoch: EPOCH,
                floor: simplex_floor,
                leader_timeout: timeouts.leader,
                certification_timeout: timeouts.certification,
                timeout_retry: timeouts.retry,
                fetch_timeout: NZDuration!(timeouts.fetch),
                fetch_retry_delay: timeouts.fetch_retry,
                view_retention: ViewDelta::new(10),
                skip: timeouts
                    .skip
                    .map_or(SkipPolicy::Disabled, |timeout| SkipPolicy::Enabled {
                        timeout,
                        budget: SkipBudget::Participants,
                    }),
                replay_buffer: NZUsize!(1024 * 1024),
                write_buffer: NZUsize!(1024 * 1024),
                page_cache: CacheRef::new(NZU16!(1024), NZUsize!(10)),
                forward: ForwardPolicy::Disabled,
                track_historical_votes: false,
            },
        );
        let (vote_sender, vote_receiver) = votes;
        let votes = (OwnVotes::<_, Commit>::new(vote_sender, cell), vote_receiver);
        let simplex = engine.start(votes, certificates, votes_resolver);
        // The first component to end stops the node: delivery with the store's error, or any of
        // CW's actors, which run until aborted.
        let delivery = delivery.map(|ended| match ended {
            Ok(Err(fatal)) => Stop::Fatal(fatal),
            Ok(Ok(())) => Stop::Corrupt("delivery ended".into()),
            Err(e) => Stop::Corrupt(format!("delivery ended: {e}")),
        });
        let actor = |name: &'static str, handle: Handle<()>| {
            handle.map(move |ended| Stop::Corrupt(format!("{name} ended: {ended:?}")))
        };
        let (stop, _, _) = future::select_all([
            delivery.boxed(),
            actor("marshal", marshal_task).boxed(),
            actor("the shard engine", shards).boxed(),
            actor("consensus", simplex).boxed(),
        ])
        .await;
        stop
    });
    Ok(task)
}

type Archive<E, V> = immutable::Archive<E, commonware_cryptography::sha256::Digest, V>;

/// Opens one of marshal's finalized archives (CW's coding harness's layout, with F4's sections),
/// as a child of `context` with `label`, under the partitions named for `name`.
async fn open<E, V>(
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
    immutable::Archive::init(
        context.child(label),
        immutable::Config {
            metadata_partition: format!("{p}-metadata"),
            freezer_table_partition: format!("{p}-freezer-table"),
            freezer_table_initial_size: 64,
            freezer_table_resize_frequency: 10,
            freezer_table_resize_chunk_size: 10,
            freezer_key_partition: format!("{p}-freezer-key"),
            freezer_key_page_cache: page_cache.clone(),
            freezer_value_partition: format!("{p}-freezer-value"),
            freezer_value_target_size: FREEZER_VALUE_TARGET,
            freezer_value_compression: None,
            ordinal_partition: format!("{p}-ordinal"),
            items_per_section: FINALIZED_SECTION,
            codec_config: codec,
            replay_buffer: buffer,
            freezer_key_write_buffer: buffer,
            freezer_value_write_buffer: buffer,
            ordinal_write_buffer: buffer,
        },
    )
    .await
    .map_err(|e| Stop::Corrupt(format!("marshal's {name} archive: {e}")))
}

/// Marshal's newest archived finalization, for AP6.
async fn newest_finalization<E>(archive: &Archive<E, Finalized>) -> Result<Option<Finalized>, Stop>
where
    E: commonware_storage::Context,
{
    let Some(index) = archive.last_index() else {
        return Ok(None);
    };
    archive
        .get(Identifier::Index(index))
        .await
        .map_err(|e| Stop::Corrupt(format!("marshal's finalization {index}: {e}")))?
        .map(Some)
        .ok_or_else(|| Stop::Corrupt(format!("marshal's finalization {index} is missing")))
}

/// Genesis, coded as marshal's start and Simplex's floor: marshal's own height-0 block when it
/// holds one (its start must match it), else the store's retained genesis header.
async fn genesis_block<E, T, St>(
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
                .ok_or_else(|| Stop::Corrupt("genesis is no longer retained".into()))?;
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

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
