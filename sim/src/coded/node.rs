//! One coded member: `kestrel_node`'s validator (M1 PR 6e). Its store is provisioned once from
//! the run's genesis, as `kestrel devnet init` will; each start runs `start::start` on it, in
//! the member's own storage namespace (`ns.rs`), then `engine::engine` on the oracle's five
//! consensus channels, registered with the node's own quotas (`channels::quota`). Each member
//! votes through its signer record (M1 PR 6g): provisioning writes the member's committee key
//! with K6's own write, and the engine gets the key K1 returns.
//!
//! Every sender is metered (`meter.rs`) and gated (`gate.rs`), and the vote channel is watched
//! (`observer.rs`, `votes.rs`). The engine's tap and the store's charge feed the run's probes
//! (`probe.rs`).

use std::sync::Arc;

use commonware_consensus::simplex::mocks::reporter;
use commonware_p2p::simulated::Oracle;
use commonware_parallel::Sequential;
use commonware_runtime::{Handle, Spawner as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;
use commonware_utils::channel::oneshot;
use commonware_utils::sync::{AsyncMutex, Mutex};
use futures::FutureExt as _;
use futures::future::{self, Either};
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;
use kestrel_execution::ledger::validity::Chain;
use kestrel_execution::state::Layout;
use kestrel_execution::store::Store;
use kestrel_node::channels::{BACKFILL, CERTIFICATES, RESOLVER, SHARDS, SYNC, VOTES, quota};
use kestrel_node::engine::{self, Network, Timeouts};
use kestrel_node::pool::Admission;
use kestrel_node::start::{self, Stop};
use kestrel_node::store::StoreTask;
use kestrel_signer::Record;

use crate::coded::Commit;
use crate::coded::gate::Gate;
use crate::coded::ns::{self, Ns};
use crate::coded::probe::Probe;
use crate::coded::retransmit::Retransmit;
use crate::committee::Validators;
use crate::load::Target;
use crate::network::Home;
use crate::observer::Observed;

pub use kestrel_node::engine::Elector;
pub type CodedReporter = reporter::Reporter<deterministic::Context, Scheme, Elector, Commit>;
pub type NodeStore = StoreTask<Ns, EightCap, Sequential>;

/// The store's layout inside a member's namespace.
pub fn layout() -> Layout<EightCap, Sequential> {
    Layout {
        prefix: "store".into(),
        translator: EightCap,
        strategy: Sequential,
    }
}

/// Provisions member `index` as init does (network D2): its signer record first (K7, then K8's
/// bind), then its store from the run's genesis, before its first start. The run's genesis is
/// built from the committee's seed keys, which `provision_record` checks K7 drew (decision
/// 0054, 9a rulings). Returns the genesis block's digest.
pub async fn provision(
    context: &deterministic::Context,
    validators: &Validators,
    index: usize,
    genesis: &[u8],
    member: &ns::Member,
) -> crate::ledger::D {
    let ns = Ns::member(
        context.child("provision"),
        ns::prefix(index),
        member.clone(),
    );
    provision_record(&ns, validators, index, genesis)
        .await
        .expect("provision the member's signer record");
    let store = Store::create(ns.child("store"), &layout(), genesis)
        .await
        .expect("provision the member's store");
    store.published().tip().header.digest
}

/// Provisions member `index`'s signer record as `kestrel devnet init` does (network D2): K7's
/// `provision`, then K8's `bind` to the genesis's chain ID, in one process. The sim's committee
/// keys come from fixed seeds that its scenarios sign with, so the member's `draw` queues its
/// seed and K7 draws it (decision 0054, the 9a ruling); the signer has no import API.
pub async fn provision_record(
    ns: &Ns,
    validators: &Validators,
    index: usize,
    genesis: &[u8],
) -> Result<(), kestrel_signer::Error> {
    let key = validators.signing_key(index);
    *ns.draw().lock() = key.to_bytes().to_vec();
    let provisioned = Record::provision(ns.child("signer")).await?;
    assert!(ns.draw().lock().is_empty(), "K7 drew other bytes");
    assert_eq!(
        provisioned.public_key(),
        &key.public_key(),
        "the record holds another key"
    );
    provisioned
        .bind(kestrel_protocol::genesis::chain_id(genesis).0)
        .await
}

/// How one coded node is built.
pub struct Spec<'a> {
    pub validators: &'a Validators,
    pub index: usize,
    pub genesis: &'a [u8],
    pub timeouts: Timeouts,
    pub probe: Probe,
    /// The node's send filter, kept across restarts.
    pub gate: Gate,
    /// The run's link profile, for TCP-like loss (`retransmit.rs`).
    pub profile: &'a Home,
    /// The member starts once this resolves: members launched together start at one instant.
    pub go: Go,
    /// What the member's contexts share (`ns::Member`): its clock offset, marshal hold and
    /// record crash point, kept across restarts.
    pub member: ns::Member,
    /// The run's ingress network, where the member takes the client channels.
    pub ingress: &'a Oracle<ValidatorKey, deterministic::Context>,
}

/// A start signal shared by the members launched together.
pub type Go = futures::future::Shared<futures::channel::oneshot::Receiver<()>>;

/// A coded node's task, shared so a check can abort it at the instant it observes something
/// (`Coded::trip`).
pub type Task = Arc<Mutex<Option<Handle<()>>>>;

/// A running coded node; aborting its task stops everything it runs.
pub struct CodedNode {
    pub reporter: CodedReporter,
    pub task: Task,
    /// Its store and admission, for the load and the checks.
    pub target: Target,
    /// Set if the node stopped (`Stop`), with why.
    pub stopped: Arc<Mutex<Option<String>>>,
}

impl CodedNode {
    /// Aborts the node and every task under it (`Coded::kill`).
    pub fn kill(self) -> (Option<Handle<()>>, Target) {
        let task = self.task.lock().take();
        if let Some(task) = &task {
            task.abort();
        }
        (task, self.target)
    }

    pub fn stopped(&self) -> Option<String> {
        self.stopped.lock().clone()
    }
}

/// A member launched and starting: `ready` waits until its engine runs.
pub struct Starting {
    reporter: CodedReporter,
    task: Handle<()>,
    stopped: Arc<Mutex<Option<String>>>,
    started: oneshot::Receiver<Target>,
}

impl Starting {
    /// The running member, or why its start stopped.
    pub async fn ready(mut self) -> Result<CodedNode, String> {
        let started = (&mut self.started).await.ok();
        self.into_node(started)
    }

    /// As `ready`, without waiting: the member back while it is still starting.
    pub fn try_ready(mut self) -> Result<Result<CodedNode, String>, Box<Self>> {
        use commonware_utils::channel::oneshot::error::TryRecvError;
        match self.started.try_recv() {
            Ok(target) => Ok(self.into_node(Some(target))),
            Err(TryRecvError::Closed) => Ok(self.into_node(None)),
            Err(TryRecvError::Empty) => Err(Box::new(self)),
        }
    }

    fn into_node(self, started: Option<Target>) -> Result<CodedNode, String> {
        match started {
            Some(target) => Ok(CodedNode {
                reporter: self.reporter,
                task: Arc::new(Mutex::new(Some(self.task))),
                target,
                stopped: self.stopped,
            }),
            None => Err(self
                .stopped
                .lock()
                .clone()
                .unwrap_or_else(|| "the member's task ended".into())),
        }
    }

    /// Aborts the member before its engine runs.
    pub async fn abort(self) {
        self.task.abort();
        let _ = self.task.await;
    }
}

/// Launches member `spec.index`: its sync service, `start`, then the engine on its five channels. Its channels
/// are registered before this returns, so members launched together all hear the first view.
pub async fn launch(
    context: &deterministic::Context,
    oracle: &Oracle<ValidatorKey, deterministic::Context>,
    spec: Spec<'_>,
) -> Starting {
    let Spec {
        validators,
        index,
        genesis,
        timeouts,
        probe,
        gate,
        profile,
        go,
        member,
        ingress,
    } = spec;
    let node = index;
    let key = validators.keys[index].clone();
    let control = oracle.control(key.clone());
    // Every channel is wrapped alike (the engine takes one sender type); only the vote
    // channel's taps read what passes. The ledger's watcher is outermost, so it judges every
    // own vote (B3, D4) before the stall's filter may drop it (Codex 6e round 1).
    let wrapped = async |id| {
        let (sender, receiver) = control.register(id, quota(id)).await.expect("register");
        let sender = Retransmit::new(context, profile, &validators.keys, node, sender);
        let channel = (probe.meter.wrap(node, id, gate.wrap(id, sender)), receiver);
        let vote = id == VOTES;
        probe
            .ledger
            .watch(node, probe.votes.tap(node, channel, vote), vote)
    };
    let (votes, certificates, resolver, backfill, shards) = (
        wrapped(VOTES).await,
        wrapped(CERTIFICATES).await,
        wrapped(RESOLVER).await,
        wrapped(BACKFILL).await,
        wrapped(SHARDS).await,
    );
    // The sync channel, on the consensus network (decision 0053): its resolver starts before
    // the store.
    let sync_channel = wrapped(SYNC).await;
    let (sync_peers, sync_blocker) = (oracle.manager(), control.clone());
    let network = Network {
        votes,
        certificates,
        resolver,
        backfill,
        shards,
        peers: oracle.manager(),
        blocker: control.clone(),
    };
    // The client channels, on the ingress network (PS1; decision 0052).
    let clients = crate::coded::ingress::register(ingress, &key).await;

    let chain_id = kestrel_protocol::genesis::chain_id(genesis);
    let participants = validators.keys.clone().try_into().expect("committee keys");
    let reporter = CodedReporter::new(
        context.child("reporter").with_attribute("node", node),
        reporter::Config {
            participants,
            scheme: validators.scheme_on(index, &chain_id),
            elector: kestrel_node::engine::pinned_elector(),
        },
    );
    let observed = Observed {
        inner: reporter.clone(),
        ledger: probe.ledger.clone(),
        node,
        me: u32::try_from(index).expect("member index"),
    };
    let params = *Chain::of(genesis).expect("the run's genesis").params();
    let genesis = genesis.to_vec();
    let stopped: Arc<Mutex<Option<String>>> = Arc::default();
    let (ready, started) = oneshot::channel::<Target>();
    // Every task the member runs is under this one, so aborting it stops them all.
    let member_key = key.clone();
    // A member that lost its stores syncs them from its peers (decision 0053, D-5), and keeps
    // doing so on every start: a finished handover opens as it is.
    let syncs = member.lost.load(core::sync::atomic::Ordering::Relaxed) > 0;
    let task = context.child("coded").with_attribute("node", node).spawn({
        let stopped = stopped.clone();
        move |context| async move {
            let _ = go.await;
            let root = Ns::member(context, ns::prefix(index), member);
            let sync = kestrel_node::sync::start(
                root.child("sync"),
                member_key.clone(),
                sync_channel,
                sync_peers,
                sync_blocker,
            );
            let started = start::start(
                root.child("node"),
                start::Config {
                    layout: layout(),
                    genesis: genesis.clone(),
                    votes: true,
                    charge: Some(probe.charge(node)),
                    begin: if syncs {
                        start::Begin::Sync(sync.fetch.clone())
                    } else {
                        start::Begin::Genesis
                    },
                },
            )
            .await;
            // A start that stops (a retired key, a missing record) ends the member; `ready`
            // reports why.
            let mut running = match started {
                Ok(running) => running,
                Err(stop) => {
                    *stopped.lock() = Some(stop.to_string());
                    return;
                }
            };
            let Some(signing) = running.key.take() else {
                unreachable!("K1 returned no key for voter {node}");
            };
            let admission = Arc::new(AsyncMutex::new(Admission::new(
                root.child("admission"),
                params,
            )));
            let target = Target {
                key: member_key,
                store: running.store.clone(),
                admission: admission.clone(),
                fetch: sync.fetch.clone(),
            };
            let tap = probe.tap(node, observed, running.store.published());
            let handle = engine::engine(
                root.child("engine"),
                &running,
                signing,
                engine::Config {
                    genesis,
                    admission,
                    timeouts,
                    tap: Some(tap),
                },
                network,
                clients,
                sync.serving.clone(),
            )
            .await
            .unwrap_or_else(|stop| unreachable!("member {node}'s engine does not start: {stop}"));
            let _ = ready.send(target);
            let stop = match future::select(handle, running.stopped().boxed()).await {
                Either::Left((Ok(stop), _)) | Either::Right((stop, _)) => stop,
                Either::Left((Err(e), _)) => Stop::Corrupt(format!("the engine ended: {e}")),
            };
            *stopped.lock() = Some(stop.to_string());
        }
    });
    Starting {
        reporter,
        task,
        stopped,
        started,
    }
}
