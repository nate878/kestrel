//! One coded run (PR 5c): the network, the committee of coded nodes, the checks every
//! scenario ends with, and T10/T11's measurements over a window of the run.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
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
use crate::coded::node::{self, CodedNode, CodedReporter, Spec, Task};
use crate::coded::ns::Member;
use crate::coded::probe::{Costs, Probe};
use crate::coded::votes::Votes;
use crate::coded::{Commit, chain, durable};
use crate::committee::{Validators, outsider};
use crate::harness::check_run;
use crate::ledger::{D, Ledger};
use crate::load::{self, Arrivals, Load, Targets, Wallets};
use crate::meter::{Meter, ms, percentile};
use crate::network::{self, Home};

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
    pub oracle: Oracle<ValidatorKey, deterministic::Context>,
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
            outsider(0),
            profile.seed,
        );
        Self {
            context,
            oracle,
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
        let recent = (0..self.nodes.len())
            .filter_map(|i| self.store(i))
            .min_by_key(|s| s.committed())
            .map(|s| s.published().tip().header.digest)
            .expect("a running member");
        let seed = self.profile.seed ^ nonce;
        self.wallets
            .spare_transfer(&self.params, nonce, recent, keys, seed)
    }

    /// Hands `tx` to every running member's admission.
    pub async fn submit(&self, tx: &Transaction) {
        let live: Vec<load::Target> = self.targets.lock().iter().flatten().cloned().collect();
        load::submit(&live, &outsider(0), tx).await;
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

    /// T10/T11's figures for blocks built in `[from, to)` (ms), with bytes counted over the
    /// meter's window. Samples are expected from every member running at the end.
    pub fn report(&self, from: u64, to: u64) -> Report {
        let n = self.validators.n();
        let live = self.nodes.iter().filter(|node| node.is_some()).count();
        let built = self.meter.built_between(from, to);
        let mut finality = Vec::new();
        let mut delivery = Vec::new();
        let mut payment = Vec::new();
        let mut final_blocks = 0;
        let mut payments = 0u64;
        let mut unreported = Vec::new();
        for (block, b) in &built {
            let reached = (0..n).filter_map(|i| self.meter.finalized_at(i, block));
            let at: Vec<u64> = reached.map(|t| t.saturating_sub(b.at)).collect();
            if at.is_empty() {
                continue;
            }
            final_blocks += 1;
            payments += u64::from(b.payments);
            finality.extend(at);
            unreported.extend(
                (0..n)
                    .filter(|&i| self.nodes[i].is_some())
                    .filter(|&i| self.meter.finalized_at(i, block).is_none())
                    .map(|i| (i, b.view)),
            );
            for i in 0..n {
                let Some(delivered) = self.meter.delivered_at(i, block) else {
                    continue;
                };
                delivery.push(delivered.saturating_sub(b.at));
                for arrived in &b.arrivals {
                    payment.push(delivered.saturating_sub(*arrived));
                }
            }
        }
        let expected = final_blocks * live;
        let per_validator: Vec<Vec<f64>> = (0..n)
            .map(|i| {
                CHANNELS
                    .iter()
                    .map(|(c, _)| self.meter.rate(i, *c))
                    .collect()
            })
            .collect();
        let total = |i: usize| per_validator[i].iter().sum::<f64>();
        let max_validator = (0..n)
            .max_by(|&a, &b| total(a).total_cmp(&total(b)))
            .unwrap_or(0);
        let views = built.iter().map(|(_, b)| b.view);
        let views = match (views.clone().min(), views.max()) {
            (Some(lo), Some(hi)) => hi - lo + 1,
            _ => 0,
        };
        Report {
            refused_votes: self.votes.refused(),
            n,
            live,
            views,
            built: built.len(),
            final_blocks,
            payments,
            missing_finality: expected.saturating_sub(finality.len()),
            unreported,
            missing_delivery: expected.saturating_sub(delivery.len()),
            expected,
            finality: Quantiles::of(&mut finality),
            delivery: Quantiles::of(&mut delivery),
            payment: Quantiles::of(&mut payment),
            upload_mean: (0..n).map(total).sum::<f64>() / n as f64,
            upload_max: total(max_validator),
            max_validator,
            per_validator,
        }
    }
}

/// p50, p95, p99 and the sample count, in ms.
#[derive(Clone, Copy, Debug, Default)]
pub struct Quantiles {
    pub p50: u64,
    pub p95: u64,
    pub p99: u64,
    pub count: usize,
}

impl Quantiles {
    fn of(values: &mut [u64]) -> Self {
        Self {
            p50: percentile(values, 50).unwrap_or(0),
            p95: percentile(values, 95).unwrap_or(0),
            p99: percentile(values, 99).unwrap_or(0),
            count: values.len(),
        }
    }
}

pub struct Report {
    /// Own votes the vote sender's rate limit refused, by (member, peer) (decision 0047).
    pub refused_votes: BTreeMap<(usize, usize), u64>,
    pub n: usize,
    /// Members running at the end, from each of which every finalized block is expected.
    pub live: usize,
    /// Views from the first to the last view in which a block was built in the window: those
    /// without a finalized block were nullified or skipped.
    pub views: u64,
    /// Blocks built in the window, and how many of them were finalized.
    pub built: usize,
    pub final_blocks: usize,
    pub payments: u64,
    /// Samples expected per measure (finalized blocks times live members), and how many of the
    /// finality reports and marshal deliveries were missing at the end of the tail: those the
    /// percentiles leave out.
    pub expected: usize,
    pub missing_finality: usize,
    /// (member, view) of each finalized block a live member never reported finalized.
    pub unreported: Vec<(usize, u64)>,
    pub missing_delivery: usize,
    /// Block finality: build to each validator's report of the finalization.
    pub finality: Quantiles,
    /// Build to marshal's delivery of the stored, finalized block at each validator.
    pub delivery: Quantiles,
    /// The payment-in-wallet proxy: payment arrival at the leader to marshal's delivery of its
    /// finalized block at each validator.
    pub payment: Quantiles,
    /// Bytes per second each validator sent, all channels: mean, and the largest sender's.
    pub upload_mean: f64,
    pub upload_max: f64,
    pub max_validator: usize,
    /// Bytes per second by validator, then by channel (`CHANNELS` order).
    pub per_validator: Vec<Vec<f64>>,
}

impl Report {
    /// Whether every finalized block was reported and delivered at every live member.
    pub fn complete(&self) -> bool {
        self.missing_finality == 0 && self.missing_delivery == 0
    }
}

/// Bytes per second as megabits per second.
pub fn mbps(bytes_per_second: f64) -> f64 {
    bytes_per_second * 8.0 / 1e6
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let q = |q: &Quantiles| {
            format!(
                "p50 {} / p95 {} / p99 {} ms (n={})",
                q.p50, q.p95, q.p99, q.count
            )
        };
        writeln!(
            f,
            "n={} views {} blocks built {} finalized {} payments {}",
            self.n, self.views, self.built, self.final_blocks, self.payments
        )?;
        writeln!(f, "  block finality   {}", q(&self.finality))?;
        writeln!(f, "  block delivered  {}", q(&self.delivery))?;
        writeln!(f, "  payment proxy    {}", q(&self.payment))?;
        writeln!(
            f,
            "  coverage         {} live members x {} blocks = {} expected; missing {} finality, {} delivery",
            self.live,
            self.final_blocks,
            self.expected,
            self.missing_finality,
            self.missing_delivery
        )?;
        writeln!(
            f,
            "  upload Mbps      mean {:.2} max {:.2} (validator {})",
            mbps(self.upload_mean),
            mbps(self.upload_max),
            self.max_validator
        )?;
        write!(
            f,
            "  per validator Mbps ({})",
            CHANNELS.map(|(_, name)| name).join(", ")
        )?;
        for (i, rates) in self.per_validator.iter().enumerate() {
            let rates: Vec<String> = rates.iter().map(|r| format!("{:.3}", mbps(*r))).collect();
            write!(f, "\n    v{i:<2} {}", rates.join(" "))?;
        }
        Ok(())
    }
}
