//! One coded run (PR 5c): the network, the committee of coded nodes and the checks every
//! scenario ends with. T10/T11's measurements are in `report.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use commonware_consensus::types::View;
use commonware_p2p::simulated::Oracle;
use commonware_runtime::{Clock as _, Handle, Supervisor as _, deterministic};
use commonware_utils::sync::Mutex;
use kestrel_consensus::key::ValidatorKey;
use kestrel_execution::ledger::execute::Params;
use kestrel_execution::ledger::validity::Chain;
use kestrel_node::channels::{BACKFILL, CERTIFICATES, Limits, RESOLVER, SHARDS, VOTES};
use kestrel_node::engine::Timeouts;
use kestrel_protocol::header::Header;
use kestrel_protocol::tx::Transaction;

use crate::coded::gate::Gate;
use crate::coded::ingress;
use crate::coded::node::{self, CodedNode, CodedReporter, Spec, Task};
use crate::coded::ns::Member;
use crate::coded::probe::{Costs, Probe};
use crate::coded::votes::Votes;
use crate::coded::{Commit, chain, durable};
use crate::committee::Validators;
use crate::harness::check_run;
use crate::ledger::{D, Ledger};
use crate::load::{self, Arrivals, Load, Targets, Wallets};
use crate::meter::{Meter, ms};
use crate::network::{self, Home};

pub use crate::coded::report::{Report, mbps};

/// A client's two channels on the ingress network.
type IngressChannels = kestrel_node::clients::Clients<
    commonware_p2p::simulated::Sender<ValidatorKey, deterministic::Context>,
    commonware_p2p::simulated::Receiver<ValidatorKey>,
>;

/// How long `check_repair` waits for lagging members to store what they missed.
const REPAIR: Duration = Duration::from_secs(120);

pub const CHANNELS: [(u64, &str); 5] = [
    (VOTES, "vote"),
    (CERTIFICATES, "certificate"),
    (RESOLVER, "resolver"),
    (BACKFILL, "backfill"),
    (SHARDS, "shards"),
];

/// A kill at a finalize-vote release (`Coded::trip`): member `node` is aborted at the first
/// finalize it releases from view `from` on, inside the send, before any other task runs.
pub struct Trip {
    pub node: usize,
    pub from: View,
    /// The view and block of that finalize, and whether the probe found the block durable.
    pub fired: Option<(View, D, bool)>,
}

/// How `Coded::start_or_halt` ended.
#[derive(Debug)]
pub enum Began {
    Running,
    Halted,
}

pub struct Coded {
    pub context: deterministic::Context,
    /// The consensus network, which tracks only the members.
    pub oracle: Oracle<ValidatorKey, deterministic::Context>,
    /// The ingress network: the members and the run's clients (`ingress::clients`). Client 0 is
    /// the load's and client 1 `submit`'s; scenarios register clients 2 and 3.
    pub ingress: Oracle<ValidatorKey, deterministic::Context>,
    submitter: IngressChannels,
    _load_client: IngressChannels,
    pub validators: Validators,
    pub profile: Home,
    pub timeouts: Timeouts,
    /// The load's accounts, funded at genesis.
    pub wallets: Arc<Wallets>,
    /// The chain's parameters, from genesis.
    pub params: Params,
    /// The run's genesis body, and its block's digest.
    pub genesis: Vec<u8>,
    pub genesis_digest: D,
    pub meter: Meter,
    pub ledger: Ledger<Commit>,
    pub votes: Votes,
    pub probe: Probe,
    pub nodes: Vec<Option<CodedNode>>,
    pub reporters: Vec<Vec<CodedReporter>>,
    /// Each member's send filter, kept across restarts.
    pub gates: Vec<Gate>,
    /// What each member's contexts share (`ns::Member`): its clock offset, marshal hold and
    /// record crash point, kept across restarts.
    pub members: Vec<Member>,
    /// Each running member's store and admission, for the load.
    targets: Targets,
    _load: Handle<()>,
    /// Each running member's task, for `trip`.
    tasks: Arc<Mutex<Vec<Option<Task>>>>,
    trip: Arc<Mutex<Option<Trip>>>,
}

impl Coded {
    pub async fn new(
        context: deterministic::Context,
        validators: Validators,
        profile: Home,
        load: Load,
    ) -> Self {
        let n = validators.n();
        let wallets = Arc::new(Wallets::new(&load));
        let genesis = chain::genesis(&validators, &wallets, ms(context.current())).encode();
        let limits = Limits::compute(&validators.keys[0]);
        let max_size = u32::try_from(limits.max_message()).expect("a frame limit");
        let oracle = network::start_sized(&context, &validators.keys, &[], max_size).await;
        profile.apply(&oracle, &validators.keys).await;
        let ingress = ingress::start(&context, &validators, &profile, &limits).await;
        let clients = ingress::clients();
        let load_client = ingress::register(&ingress, &clients[0]).await;
        let submitter = ingress::register(&ingress, &clients[1]).await;
        let ledger = Ledger::default();
        let tasks: Arc<Mutex<Vec<Option<Task>>>> = Arc::new(Mutex::new(vec![None; n]));
        let trip: Arc<Mutex<Option<Trip>>> = Arc::default();
        // B3 at every finalize-vote release: marshal's synced cache holds the block.
        let probe = {
            let (context, tasks, trip) =
                (Arc::new(context.child("b3")), tasks.clone(), trip.clone());
            move |node: usize, view: View, payload: &Commit| {
                let block = payload.block();
                let durable = durable::holds(&context, node, view, &block);
                if let Some(t) = trip.lock().as_mut()
                    && t.node == node
                    && view >= t.from
                    && t.fired.is_none()
                {
                    t.fired = Some((view, block, durable));
                    if let Some(Some(task)) = tasks.lock().get(node)
                        && let Some(handle) = task.lock().as_ref()
                    {
                        handle.abort();
                    }
                }
                durable
            }
        };
        ledger.set_durable(Arc::new(probe));
        let meter = Meter::default();
        let votes = Votes::new(
            context.child("votes"),
            validators.keys.clone(),
            meter.clone(),
        );
        let arrivals = Arrivals::default();
        let probe = Probe::new(
            context.child("probe"),
            validators.keys.clone(),
            meter.clone(),
            ledger.clone(),
            votes.clone(),
            arrivals.clone(),
        );
        let members: Vec<Member> = (0..n).map(|_| Member::default()).collect();
        let mut genesis_digest = None;
        for (i, member) in members.iter().enumerate() {
            genesis_digest =
                Some(node::provision(&context, &validators, i, &genesis, member).await);
        }
        let targets: Targets = Arc::new(Mutex::new(vec![None; n]));
        let params = *Chain::of(&genesis).expect("the run's genesis").params();
        let load_task = load::spawn(
            context.child("load"),
            load,
            wallets.clone(),
            params,
            targets.clone(),
            arrivals,
            load_client.transactions.0.clone(),
            profile.seed,
        );
        Self {
            context,
            oracle,
            ingress,
            submitter,
            _load_client: load_client,
            validators,
            profile,
            timeouts: Timeouts::HOME,
            wallets,
            params,
            genesis,
            genesis_digest: genesis_digest.expect("a member"),
            meter,
            ledger,
            votes,
            probe,
            nodes: (0..n).map(|_| None).collect(),
            reporters: vec![Vec::new(); n],
            gates: (0..n).map(|_| Gate::default()).collect(),
            members,
            targets,
            _load: load_task,
            tasks,
            trip,
        }
    }

    /// From now on, members started pay decision 0042's costs for their store work.
    pub fn charge(&mut self, costs: Costs) {
        self.probe.costs = Some(costs);
    }

    pub async fn start(&mut self, i: usize) {
        if let Err(stop) = self.try_start(i).await {
            unreachable!("member {i} does not start: {stop}");
        }
    }

    /// Starts member `i`; its start's stop if it does not start.
    pub async fn try_start(&mut self, i: usize) -> Result<(), String> {
        let (go, signal) = futures::channel::oneshot::channel();
        let starting = self.launch(i, futures::FutureExt::shared(signal)).await;
        let _ = go.send(());
        let node = starting.ready().await?;
        self.started(i, node);
        Ok(())
    }

    /// Starts member `i` with its crash point armed: returns once it runs or halts at the
    /// point; a start that stops fails the run. A member halted before its engine runs is aborted here; one halted later
    /// runs on, and `kill` collects it.
    pub async fn start_or_halt(&mut self, i: usize) -> Began {
        let (go, signal) = futures::channel::oneshot::channel();
        let mut starting = self.launch(i, futures::FutureExt::shared(signal)).await;
        let _ = go.send(());
        loop {
            starting = match starting.try_ready() {
                Ok(Ok(node)) => {
                    self.started(i, node);
                    return Began::Running;
                }
                Ok(Err(stop)) => unreachable!("member {i} stopped before its crash point: {stop}"),
                Err(starting) => *starting,
            };
            if self.members[i].crash.halted().is_some() {
                starting.abort().await;
                return Began::Halted;
            }
            self.context.sleep(Duration::from_millis(1)).await;
        }
    }

    async fn launch(&self, i: usize, go: node::Go) -> node::Starting {
        node::launch(
            &self.context,
            &self.oracle,
            Spec {
                validators: &self.validators,
                index: i,
                genesis: &self.genesis,
                timeouts: self.timeouts,
                probe: self.probe.clone(),
                gate: self.gates[i].clone(),
                profile: &self.profile,
                go,
                member: self.members[i].clone(),
                ingress: &self.ingress,
            },
        )
        .await
    }

    fn started(&mut self, i: usize, node: CodedNode) {
        self.tasks.lock()[i] = Some(node.task.clone());
        self.targets.lock()[i] = Some(node.target.clone());
        self.reporters[i].push(node.reporter.clone());
        self.nodes[i] = Some(node);
    }

    /// Kills member `i` as `Sim::kill` does: every task under it has ended before this returns,
    /// and only its synced storage remains. `start` restarts it from that storage.
    pub async fn kill(&mut self, i: usize) {
        if let Some(node) = self.nodes[i].take() {
            self.tasks.lock()[i] = None;
            self.targets.lock()[i] = None;
            let (task, target) = node.kill();
            if let Some(task) = task {
                let _ = task.await;
            }
            // A reader still holding the store (the load, a check) closes nothing: take it out.
            drop(target.store.shared().write().await.take());
            self.context.sleep(Duration::from_millis(1)).await;
        }
    }

    /// Starts every member at the same instant, as a devnet's members start together: each
    /// member's start takes simulated time (its stores open), and one started late misses the
    /// first view's shards.
    pub async fn start_all(&mut self) {
        self.start_together(&(0..self.validators.n()).collect::<Vec<_>>())
            .await;
    }

    /// Starts every member but `skip` at the same instant, as `start_all`.
    pub async fn start_all_but(&mut self, skip: usize) {
        let members: Vec<usize> = (0..self.validators.n()).filter(|&i| i != skip).collect();
        self.start_together(&members).await;
    }

    async fn start_together(&mut self, members: &[usize]) {
        let (go, signal) = futures::channel::oneshot::channel();
        let signal = futures::FutureExt::shared(signal);
        let mut launched = Vec::new();
        for &i in members {
            launched.push((i, self.launch(i, signal.clone()).await));
        }
        let _ = go.send(());
        for (i, starting) in launched {
            let node = starting.ready().await.expect("the member started");
            self.started(i, node);
        }
    }

    /// Starts member `i` at `at[i]` from now, as members whose processes start at different
    /// times: a member's channels exist only from its start. Members due together launch
    /// together. Returns each member's actual launch time (ms), which a group's registration
    /// can push past its offset.
    pub async fn start_staggered(&mut self, at: &[Duration]) -> Vec<u64> {
        let t0 = self.context.current();
        let mut due: Vec<Duration> = at.to_vec();
        due.sort();
        due.dedup();
        let mut launched = Vec::new();
        let mut launched_at = vec![0; at.len()];
        for offset in due {
            if let Ok(wait) = (t0 + offset).duration_since(self.context.current()) {
                self.context.sleep(wait).await;
            }
            let (go, signal) = futures::channel::oneshot::channel();
            let signal = futures::FutureExt::shared(signal);
            let group: Vec<usize> = (0..at.len()).filter(|&i| at[i] == offset).collect();
            for &i in &group {
                launched_at[i] = ms(self.context.current());
            }
            let starting =
                futures::future::join_all(group.iter().map(|&i| self.launch(i, signal.clone())))
                    .await;
            let _ = go.send(());
            launched.extend(group.into_iter().zip(starting));
        }
        for (i, starting) in launched {
            let node = starting.ready().await.expect("the member started");
            self.started(i, node);
        }
        launched_at
    }

    /// The spare account's transfer with `nonce` (`Wallets::spare_transfer`), naming the lowest
    /// running member's tip as `recent`.
    pub fn spare_transfer(&self, nonce: u64, keys: bool) -> Transaction {
        self.spare_transfer_tipped(nonce, keys, 0)
    }

    /// As [`Coded::spare_transfer`], with `tip`.
    pub fn spare_transfer_tipped(&self, nonce: u64, keys: bool, tip: u64) -> Transaction {
        let recent = (0..self.nodes.len())
            .filter_map(|i| self.store(i))
            .min_by_key(|s| s.committed())
            .map(|s| s.published().tip().header.digest)
            .expect("a running member");
        let seed = self.profile.seed ^ nonce ^ tip;
        self.wallets
            .spare_transfer(&self.params, nonce, recent, keys, tip, seed)
    }

    /// Sends `tx` from client 1 to every running member over the ingress network (T1).
    pub async fn submit(&self, tx: &Transaction) {
        let live: Vec<load::Target> = self.targets.lock().iter().flatten().cloned().collect();
        let mut sender = self.submitter.transactions.0.clone();
        load::submit(&self.context, &mut sender, &live, tx).await;
    }

    /// Steps every member's clock by `ms` (forward when positive), as a wall clock is stepped.
    pub fn step_clocks(&self, ms: i64) {
        for member in &self.members {
            member
                .skew
                .fetch_add(ms, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Member `i`'s store, while it runs.
    pub fn store(&self, i: usize) -> Option<node::NodeStore> {
        self.nodes[i].as_ref().map(|n| n.target.store.clone())
    }

    /// Member `i`'s committed tip, while it runs.
    pub fn tip(&self, i: usize) -> Option<Header> {
        self.store(i).map(|s| s.published().tip().header)
    }

    /// Member `i`'s committed header at `height`, while it runs.
    pub async fn header_at(&self, i: usize, height: u64) -> Option<Header> {
        let store = self.store(i)?;
        let shared = store.shared();
        let slot = shared.read().await;
        let retained = slot
            .as_ref()?
            .retained(height)
            .await
            .expect("the archive")?;
        Some(Header::decode(&retained.header).expect("a retained header"))
    }

    /// Every running member's tip, each checked against the highest member's header at its
    /// height: one chain, one execution (G1, D1).
    pub async fn agreed_tips(&self) -> Vec<Option<u64>> {
        let tips: Vec<Option<Header>> = (0..self.nodes.len()).map(|i| self.tip(i)).collect();
        let reference = (0..tips.len()).max_by_key(|&i| tips[i].map_or(0, |t| t.height));
        let mut out = Vec::new();
        for (i, tip) in tips.iter().enumerate() {
            if let (Some(tip), Some(r)) = (tip, reference) {
                let theirs = self.header_at(r, tip.height).await;
                assert_eq!(theirs, Some(*tip), "member {i} at height {}", tip.height);
            }
            out.push(tip.map(|t| t.height));
        }
        out
    }

    /// Aborts member `node` at the first finalize it releases from view `from` on (`Trip`).
    /// `kill` then collects it.
    pub fn trip(&self, node: usize, from: View) {
        *self.trip.lock() = Some(Trip {
            node,
            from,
            fired: None,
        });
    }

    /// The tripped finalize: its view and block, and whether the block was durable at release.
    pub fn tripped(&self) -> Option<(View, D, bool)> {
        self.trip.lock().as_ref().and_then(|t| t.fired)
    }

    /// Closes the meter's window `[from, now)`, waits `tail` for its last blocks to finalize
    /// everywhere, runs the checks and reports the window.
    pub async fn finish(&mut self, from: u64, tail: Duration) -> Report {
        let to = ms(self.context.current());
        self.meter.close(self.context.current());
        self.context.sleep(tail).await;
        self.check().await;
        self.check_repair(to).await;
        self.report(from, to)
    }

    /// Waits, up to 5 s, for a moment when every finalized block has been delivered by some
    /// member. M3 (`check`) walks parents the probe records at marshal's delivery, which can
    /// come a few ms after Simplex reports the finalization; a block still undelivered after
    /// 5 s fails M3 as before.
    async fn settle(&self) {
        let step = Duration::from_millis(10);
        let mut waited = Duration::ZERO;
        while waited < Duration::from_secs(5) {
            let parents = self.ledger.parents();
            let undelivered = self
                .ledger
                .finalized()
                .iter()
                .any(|(_, _, payload)| !parents.contains_key(&payload.block()));
            if !undelivered {
                return;
            }
            self.context.sleep(step).await;
            waited += step;
        }
    }

    /// Archive repair, apart from B3: every live member, lagging ones included, has had every
    /// block finalized anywhere and built before `until` (ms) delivered by marshal, which
    /// delivers a finalized block only once it is stored. Waits up to `REPAIR` for members
    /// still catching up, then asserts.
    pub async fn check_repair(&self, until: u64) {
        let mut waited = Duration::ZERO;
        while !self.unrepaired(until).is_empty() && waited < REPAIR {
            self.context.sleep(Duration::from_millis(100)).await;
            waited += Duration::from_millis(100);
        }
        let missing = self.unrepaired(until);
        assert!(
            missing.is_empty(),
            "finalized blocks never stored, (member, views): {missing:?}"
        );
    }

    /// Per live member, the views of finalized blocks built before `until` it has not stored.
    fn unrepaired(&self, until: u64) -> Vec<(usize, Vec<u64>)> {
        let finalized: BTreeSet<D> = self
            .ledger
            .finalized()
            .into_iter()
            .map(|(_, _, payload)| payload.block())
            .collect();
        let built = self.meter.built_between(0, until);
        (0..self.nodes.len())
            .filter(|&i| self.nodes[i].is_some())
            .map(|i| {
                let views = built
                    .iter()
                    .filter(|(block, _)| finalized.contains(block))
                    .filter(|(block, _)| self.meter.delivered_at(i, block).is_none())
                    .map(|(_, b)| b.view)
                    .collect::<Vec<_>>();
                (i, views)
            })
            .filter(|(_, views)| !views.is_empty())
            .collect()
    }

    /// The checks every scenario ends with (`harness::check_run`), every node honest, once
    /// every finalized block has been delivered somewhere (`settle`).
    pub async fn check(&mut self) {
        self.settle().await;
        for (i, node) in self.nodes.iter().enumerate() {
            if let Some(stop) = node.as_ref().and_then(CodedNode::stopped) {
                unreachable!("node {i} stopped during the run: {stop}");
            }
        }
        let roots = BTreeMap::from([(self.genesis_digest, View::zero())]);
        check_run(
            self.reporters.iter().flatten(),
            &self.ledger,
            |_| true,
            &roots,
        );
    }
}
