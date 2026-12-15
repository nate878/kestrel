//! One coded member: `kestrel_node`'s validator (M1 PR 6e). Its store is provisioned once from
//! the run's genesis, as `kestrel devnet init` will; each start runs `start::start` on it, in
//! the member's own storage namespace (`ns.rs`), then `engine::engine` on the oracle's five
//! consensus channels, registered with the node's own quotas (`channels::quota`). The member
//! does not vote through a signer record (6g's): its key goes to the engine directly.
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
use kestrel_node::channels::{BACKFILL, CERTIFICATES, RESOLVER, SHARDS, VOTES, quota};
use kestrel_node::engine::{self, Network, Timeouts};
use kestrel_node::pool::Admission;
use kestrel_node::start::{self, Stop};
use kestrel_node::store::StoreTask;

use crate::coded::Commit;
use crate::coded::gate::Gate;
use crate::coded::ns::{self, Ns};
use crate::coded::probe::Probe;
use crate::coded::retransmit::Retransmit;
use crate::committee::Validators;
use crate::load::{self, Target};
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

/// Creates member `index`'s store from the run's genesis (provisioning, before its first start).
/// Returns the genesis block's digest.
pub async fn provision(
    context: &deterministic::Context,
    index: usize,
    genesis: &[u8],
) -> crate::ledger::D {
    let store = Store::create(
        Ns::new(context.child("provision"), ns::prefix(index)),
        &layout(),
        genesis,
    )
    .await
    .expect("provision the member's store");
    store.published().tip().header.digest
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
    /// The member's clock offset (`ns::Skew`), kept across restarts.
    pub skew: ns::Skew,
    /// The member's marshal hold (`ns::Hold`), kept across restarts.
    pub hold: ns::Hold,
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
    pub async fn ready(self) -> CodedNode {
        let target = self.started.await.expect("the member started");
        CodedNode {
            reporter: self.reporter,
            task: Arc::new(Mutex::new(Some(self.task))),
            target,
            stopped: self.stopped,
        }
    }
}

/// Launches member `spec.index`: `start`, then the engine on its five channels. Its channels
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
        skew,
        hold,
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
    let network = Network {
        votes,
        certificates,
        resolver,
        backfill,
        shards,
        peers: oracle.manager(),
        blocker: control.clone(),
    };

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
    let signing = Box::new(validators.signing_key(index));
    let stopped: Arc<Mutex<Option<String>>> = Arc::default();
    let (ready, started) = oneshot::channel::<Target>();
    // Every task the member runs is under this one, so aborting it stops them all.
    let task = context.child("coded").with_attribute("node", node).spawn({
        let stopped = stopped.clone();
        move |context| async move {
            let _ = go.await;
            let root = Ns::skewed(context, ns::prefix(index), skew, hold);
            let running = start::start(
                root.child("node"),
                start::Config {
                    layout: layout(),
                    genesis: genesis.clone(),
                    votes: false,
                    charge: Some(probe.charge(node)),
                },
            )
            .await
            .unwrap_or_else(|stop| unreachable!("member {node} does not start: {stop}"));
            let admission = Arc::new(AsyncMutex::new(Admission::new(
                root.child("admission"),
                params,
            )));
            let target = Target {
                admission: admission.clone(),
                store: running.store.clone(),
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
            )
            .await
            .unwrap_or_else(|stop| unreachable!("member {node}'s engine does not start: {stop}"));
            let _verifier = load::verify(root.child("verifier"), target.clone());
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
