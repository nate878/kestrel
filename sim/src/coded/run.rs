//! One coded run (PR 5c): the network, the committee of coded nodes, the checks every
//! scenario ends with, and T10/T11's measurements over a window of the run.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use commonware_consensus::types::View;
use commonware_cryptography::Digestible as _;
use commonware_p2p::max_message_size;
use commonware_p2p::simulated::Oracle;
use commonware_runtime::{Clock as _, Supervisor as _, deterministic};
use commonware_utils::sync::Mutex;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::coded::app::Load;
use crate::coded::block::Commit;
use crate::coded::gate::Gate;
use crate::coded::node::{self, CodedNode, CodedReporter, Spec, Task};
use crate::coded::votes::Votes;
use crate::coded::{Variant, durable, exec};
use crate::committee::Validators;
use crate::harness::check_run;
use crate::ledger::{D, Ledger};
use crate::meter::{Meter, ms, percentile};
use crate::network::{self, BACKFILL, CERTIFICATE, Home, RESOLVER, SHARDS, VOTE};
use crate::node::Timeouts;

/// How long `check_repair` waits for lagging members to store what they missed.
const REPAIR: Duration = Duration::from_secs(120);

pub const CHANNELS: [(u64, &str); 5] = [
    (VOTE, "vote"),
    (CERTIFICATE, "certificate"),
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

/// The run's reference executor and each member's executor handle.
pub struct Execution {
    pub oracle: Arc<exec::Oracle>,
    pub members: Vec<exec::Member>,
    /// When set, members also certify through their stores and pay this much simulated time
    /// per executed block (`certify.rs`).
    pub cost: Option<std::time::Duration>,
}

pub struct Coded {
    pub context: deterministic::Context,
    pub oracle: Oracle<ValidatorKey, deterministic::Context>,
    pub validators: Validators,
    pub profile: Home,
    pub timeouts: Timeouts,
    pub load: Load,
    /// When payments start arriving (ms).
    pub start: u64,
    pub meter: Meter,
    pub ledger: Ledger<Commit>,
    pub votes: Votes,
    pub nodes: Vec<Option<CodedNode>>,
    pub reporters: Vec<Vec<CodedReporter>>,
    /// Each member's send filter, kept across restarts.
    pub gates: Vec<Gate>,
    /// Execution of finalized blocks, when enabled (`execute`).
    pub execution: Option<Execution>,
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
        let n = u32::try_from(validators.n()).expect("small committee");
        let max_size = max_message_size([
            commonware_consensus::simplex::max_payload_size::<Scheme, Commit>(n),
            commonware_consensus::marshal::max_payload_size::<Variant, Scheme>(n, &()),
        ]);
        let oracle = network::start_sized(&context, &validators.keys, &[], max_size).await;
        profile.apply(&oracle, &validators.keys).await;
        let n = validators.n();
        let start = ms(context.current());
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
        let votes = Votes::new(context.child("votes"), validators.keys.clone());
        Self {
            context,
            oracle,
            validators,
            profile,
            timeouts: Timeouts::HOME,
            load,
            start,
            meter: Meter::default(),
            ledger,
            votes,
            nodes: (0..n).map(|_| None).collect(),
            reporters: vec![Vec::new(); n],
            gates: (0..n).map(|_| Gate::default()).collect(),
            execution: None,
            tasks,
            trip,
        }
    }

    pub async fn start(&mut self, i: usize) {
        let node = node::start(
            &self.context,
            &self.oracle,
            Spec {
                validators: &self.validators,
                index: i,
                timeouts: self.timeouts,
                load: self.load,
                start: self.start,
                meter: self.meter.clone(),
                ledger: self.ledger.clone(),
                gate: self.gates[i].clone(),
                profile: &self.profile,
                votes: self.votes.clone(),
                exec: self
                    .execution
                    .as_ref()
                    .map(|e| (e.oracle.clone(), e.members[i].clone(), e.cost)),
            },
        )
        .await;
        self.tasks.lock()[i] = Some(node.task.clone());
        self.reporters[i].push(node.reporter.clone());
        self.nodes[i] = Some(node);
    }

    /// Kills member `i` as `Sim::kill` does: every task under it has ended before this returns,
    /// and only its synced storage remains. `start` restarts it from that storage.
    pub async fn kill(&mut self, i: usize) {
        if let Some(node) = self.nodes[i].take() {
            self.tasks.lock()[i] = None;
            if let Some(task) = node.kill() {
                let _ = task.await;
            }
            self.context
                .sleep(std::time::Duration::from_millis(1))
                .await;
        }
    }

    /// Members started from now on execute every finalized block before acknowledging it
    /// (storage spec G5, `exec.rs`).
    pub async fn execute(&mut self) {
        let oracle = exec::Oracle::new(self.context.child("oracle")).await;
        let members = (0..self.validators.n())
            .map(|_| exec::Member::default())
            .collect();
        self.execution = Some(Execution {
            oracle,
            members,
            cost: None,
        });
    }

    /// As `execute`, and members started from now on also certify through their stores,
    /// paying `cost` of simulated time per executed block (`certify.rs`).
    pub async fn execute_certifying(&mut self, cost: std::time::Duration) {
        self.execute().await;
        if let Some(e) = self.execution.as_mut() {
            e.cost = Some(cost);
        }
    }

    pub async fn start_all(&mut self) {
        for i in 0..self.validators.n() {
            self.start(i).await;
        }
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
        self.check();
        self.check_repair(to).await;
        self.report(from, to)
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

    /// The checks every scenario ends with (`harness::check_run`), every node honest.
    pub fn check(&mut self) {
        for (i, node) in self.nodes.iter_mut().enumerate() {
            if let Some(node) = node {
                assert!(!node.stopped(), "node {i} stopped during the run");
            }
        }
        let (genesis, _) = node::genesis(&self.validators);
        let roots = BTreeMap::from([(genesis.digest(), View::zero())]);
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
        let mut payments = 0;
        for (block, b) in &built {
            let reached = (0..n).filter_map(|i| self.meter.finalized_at(i, block));
            let at: Vec<u64> = reached.map(|t| t.saturating_sub(b.at)).collect();
            if at.is_empty() {
                continue;
            }
            final_blocks += 1;
            payments += u64::from(b.payments);
            finality.extend(at);
            for i in 0..n {
                let Some(delivered) = self.meter.delivered_at(i, block) else {
                    continue;
                };
                delivery.push(delivered.saturating_sub(b.at));
                for k in b.before + 1..=b.before + u64::from(b.payments) {
                    let arrived = self.start + k * 1000 / self.load.rate.max(1);
                    payment.push(delivered.saturating_sub(arrived));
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
            n,
            live,
            views,
            built: built.len(),
            final_blocks,
            payments,
            missing_finality: expected.saturating_sub(finality.len()),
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
