//! One coded validator: Simplex (with Patches 3 and 4) whose automaton, relay and reporter is
//! CW's coding `Marshaled` around the dummy-payload application, CW's coding marshal actor
//! with its p2p resolver, and CW's shard engine. Wired as CW's coding harness wires them
//! (`marshal/mocks/harness.rs`), with Simplex configured as the mock-application node is
//! (`node.rs`). Every sender is metered (`meter.rs`).

use std::sync::Arc;
use std::time::Duration;

use commonware_actor::Feedback;
use commonware_consensus::marshal::coding::types::{CodedBlock, hash_context};
use commonware_consensus::marshal::coding::{Marshaled, MarshaledConfig, shards};
use commonware_consensus::marshal::core::Actor;
use commonware_consensus::marshal::resolver::p2p as resolver;
use commonware_consensus::marshal::{Config, Start};
use commonware_consensus::simplex::Engine;
use commonware_consensus::simplex::config::{self, ForwardPolicy, SkipBudget, SkipPolicy};
use commonware_consensus::simplex::mocks::reporter;
use commonware_consensus::simplex::types::Activity;
use commonware_consensus::types::coding::Commitment;
use commonware_consensus::types::{FixedEpocher, ViewDelta};
use commonware_consensus::{CertifiableBlock as _, Reporter, Reporters, Viewable as _};
use commonware_cryptography::{Digested, Digestible as _, Sha256};
use commonware_p2p::simulated::Oracle;
use commonware_parallel::Sequential;
use commonware_runtime::buffer::paged::CacheRef;
use commonware_runtime::{Clock as _, Handle, Spawner as _, Supervisor as _, deterministic};
use commonware_utils::sync::Mutex;
use commonware_utils::{NZDuration, NZU16, NZU64, NZUsize};
use futures::FutureExt as _;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::coded::app::{Load, PayApp};
use crate::coded::block::{Commit, PayBlock};
use crate::coded::certify::Certifier;
use crate::coded::gate::Gate;
use crate::coded::retransmit::Retransmit;
use crate::coded::votes::Votes;
use crate::coded::{EPOCH, GENESIS_CODING, Provider, Variant, exec, store};
use crate::committee::Validators;
use crate::ledger::Ledger;
use crate::meter::Meter;
use crate::network::{BACKFILL, CERTIFICATE, Home, QUOTA, RESOLVER, SHARDS, VOTE};
use crate::node::{Elector, Timeouts, pinned_elector};
use crate::observer::Observed;

pub type CodedReporter = reporter::Reporter<deterministic::Context, Scheme, Elector, Commit>;

/// The genesis block and its commitment, which every coded node starts from.
pub fn genesis(
    validators: &Validators,
) -> (
    Arc<CodedBlock<PayBlock, crate::coded::block::Rs, Sha256>>,
    Commit,
) {
    let inner = PayBlock::genesis(validators.keys[0].clone());
    let digest = inner.digest();
    let commitment = Commitment::from((
        digest,
        digest,
        hash_context::<Sha256, _>(&inner.context()),
        GENESIS_CODING,
    ));
    let block = CodedBlock::precomputed(Digested::precomputed(inner, digest), commitment);
    (Arc::new(block), commitment)
}

/// How one coded node is built.
pub struct Spec<'a> {
    pub validators: &'a Validators,
    pub index: usize,
    pub timeouts: Timeouts,
    pub load: Load,
    /// When payments start arriving (ms).
    pub start: u64,
    pub meter: Meter,
    pub ledger: Ledger<Commit>,
    /// The node's send filter, kept across restarts.
    pub gate: Gate,
    /// The run's link profile, for TCP-like loss (`retransmit.rs`).
    pub profile: &'a Home,
    /// The run's vote and view timings (`votes.rs`).
    pub votes: Votes,
    /// Execution of finalized blocks (`exec.rs`), when the run enables it, and the cost per
    /// executed block when members also certify through their stores (`certify.rs`).
    pub exec: Option<(Arc<exec::Oracle>, exec::Member, Option<Duration>)>,
}

/// A coded node's task, shared so a check can abort it at the instant it observes something
/// (`Coded::trip`).
pub type Task = Arc<Mutex<Option<Handle<()>>>>;

/// A running coded node; aborting its task stops everything it runs.
pub struct CodedNode {
    pub reporter: CodedReporter,
    pub task: Task,
    ended: bool,
}

impl CodedNode {
    /// Aborts the node and every task under it (`Coded::kill`).
    pub fn kill(self) -> Option<Handle<()>> {
        let task = self.task.lock().take();
        if let Some(task) = &task {
            task.abort();
        }
        task
    }

    pub fn stopped(&mut self) -> bool {
        if !self.ended {
            self.ended = self
                .task
                .lock()
                .as_mut()
                .is_none_or(|task| task.now_or_never().is_some());
        }
        self.ended
    }
}

/// Records when this node's engine reports each finalization (T11's "local finalization").
#[derive(Clone)]
struct Timed {
    context: Arc<deterministic::Context>,
    meter: Meter,
    votes: Votes,
    node: usize,
}

impl Reporter for Timed {
    type Activity = Activity<Scheme, Commit>;

    fn report(&mut self, activity: Self::Activity) -> Feedback {
        if let Activity::Notarization(_) | Activity::Nullification(_) | Activity::Finalization(_) =
            &activity
        {
            self.votes.ended(self.node, activity.view().get());
        }
        if let Activity::Finalization(f) = &activity {
            self.meter.finalized(
                self.node,
                f.proposal.payload.block(),
                self.context.current(),
            );
        }
        Feedback::Ok
    }
}

/// Starts member `spec.index` as a coded node, registering its five channels.
pub async fn start(
    context: &deterministic::Context,
    oracle: &Oracle<ValidatorKey, deterministic::Context>,
    spec: Spec<'_>,
) -> CodedNode {
    let Spec {
        validators,
        index,
        timeouts,
        load,
        start,
        meter,
        ledger,
        gate,
        profile,
        votes,
        exec,
    } = spec;
    let node = index;
    let key = validators.keys[index].clone();
    let scheme = validators.scheme(index);
    let provider = Provider::new(scheme.clone());
    let context = context.child("coded").with_attribute("node", node);

    let control = oracle.control(key.clone());
    let channel = async |id| {
        let (sender, receiver) = control.register(id, QUOTA).await.expect("register");
        let sender = Retransmit::new(&context, profile, &validators.keys, node, sender);
        (meter.wrap(node, id, gate.wrap(id, sender)), receiver)
    };
    let (vote, certificate, votes_resolver, backfill, shard_net) = (
        channel(VOTE).await,
        channel(CERTIFICATE).await,
        channel(RESOLVER).await,
        channel(BACKFILL).await,
        channel(SHARDS).await,
    );
    let vote = votes.tap(node, ledger.watch(node, vote, true));

    let participants = validators.keys.clone().try_into().expect("committee keys");
    let reporter = CodedReporter::new(
        context.child("reporter"),
        reporter::Config {
            participants,
            scheme: scheme.clone(),
            elector: pinned_elector(),
        },
    );
    let observed = Observed {
        inner: reporter.clone(),
        ledger: ledger.clone(),
        node,
        me: u32::try_from(index).expect("member index"),
    };
    let (genesis_block, genesis_commitment) = genesis(validators);
    let peers = oracle.manager();
    let blocker = control.clone();
    let task = context.child("node").spawn(move |context| async move {
        let config = Config {
            provider: provider.clone(),
            epocher: FixedEpocher::new(NZU64!(1 << 40)),
            start: Start::Genesis(genesis_block),
            partition_prefix: format!("coded-{node}"),
            mailbox_size: NZUsize!(1024),
            view_retention: ViewDelta::new(10),
            max_repair: NZUsize!(10),
            max_pending_acks: NZUsize!(4),
            block_codec_config: (),
            prunable_items_per_section: NZU64!(10),
            replay_buffer: NZUsize!(1024 * 1024),
            key_write_buffer: NZUsize!(1024 * 1024),
            value_write_buffer: NZUsize!(1024 * 1024),
            page_cache: CacheRef::new(NZU16!(1024), NZUsize!(10)),
            strategy: Sequential,
        };
        let resolver = resolver::init(
            context.child("resolver"),
            resolver::Config {
                public_key: key.clone(),
                peer_provider: peers.clone(),
                blocker: blocker.clone(),
                mailbox_size: config.mailbox_size,
                fetch_timeout: NZDuration!(timeouts.fetch),
                fetch_retry_delay: timeouts.fetch_retry,
                priority_requests: false,
                priority_responses: false,
            },
            backfill,
        );
        let (finalizations, blocks) = store::open(&context, &config).await;
        let (shard_engine, shard_mailbox) = shards::Engine::new(
            context.child("shards"),
            shards::Config {
                scheme_provider: provider.clone(),
                blocker: blocker.clone(),
                block_codec_config: (),
                strategy: Sequential,
                mailbox_size: NZUsize!(1024),
                peer_buffer_size: NZUsize!(64),
                records: NZUsize!(64),
                peer_provider: peers,
            },
        );
        shard_engine.start(shard_net);
        let certify = exec.as_ref().and_then(|(oracle, member, cost)| {
            cost.map(|cost| {
                Certifier::start(
                    context.child("certifier"),
                    oracle.clone(),
                    member.clone(),
                    cost,
                )
            })
        });
        let exec = exec.map(|(oracle, member, cost)| {
            exec::spawn(context.child("exec"), node, oracle, member, cost)
        });
        let app = PayApp {
            context: Arc::new(context.child("app")),
            node,
            load,
            start,
            meter: meter.clone(),
            ledger,
            exec,
            certify,
        };
        let (actor, marshal, _floor) = Actor::<_, Variant, _, _, _, _, _, _>::init(
            context.child("marshal"),
            finalizations,
            blocks,
            config,
        )
        .await;
        let _marshal = actor.start(app.clone(), shard_mailbox.clone(), resolver);
        let marshaled = Marshaled::new(
            context.child("marshaled"),
            MarshaledConfig {
                application: app,
                marshal,
                shards: shard_mailbox,
                scheme_provider: provider,
                strategy: Sequential,
                epocher: FixedEpocher::new(NZU64!(1 << 40)),
            },
        );
        let timed = Timed {
            context: Arc::new(context.child("timed")),
            meter,
            votes,
            node,
        };
        let reporters = Reporters::from((observed, Reporters::from((timed, marshaled.clone()))));
        let engine = Engine::new(
            context.child("engine"),
            config::Config {
                scheme,
                elector: pinned_elector(),
                blocker,
                automaton: marshaled.clone(),
                relay: marshaled,
                reporter: reporters,
                strategy: Sequential,
                partition: format!("coded-voter-{node}"),
                mailbox_size: NZUsize!(1024),
                epoch: EPOCH,
                floor: config::Floor::Genesis(genesis_commitment),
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
        let _ = engine.start(vote, certificate, votes_resolver).await;
    });
    CodedNode {
        reporter,
        task: Arc::new(Mutex::new(Some(task))),
        ended: false,
    }
}
