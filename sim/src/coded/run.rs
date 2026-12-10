//! One coded run (PR 5c): the network, the committee of coded nodes, the checks every
//! scenario ends with, and T10/T11's measurements over a window of the run.

use std::collections::BTreeMap;
use std::fmt;

use commonware_consensus::types::View;
use commonware_cryptography::Digestible as _;
use commonware_p2p::max_message_size;
use commonware_p2p::simulated::Oracle;
use commonware_runtime::{Clock as _, deterministic};
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::coded::Variant;
use crate::coded::app::Load;
use crate::coded::block::Commit;
use crate::coded::gate::Gate;
use crate::coded::node::{self, CodedNode, CodedReporter, Spec};
use crate::committee::Validators;
use crate::harness::check_run;
use crate::ledger::Ledger;
use crate::meter::{Meter, ms, percentile};
use crate::network::{self, BACKFILL, CERTIFICATE, Home, RESOLVER, SHARDS, VOTE};
use crate::node::Timeouts;

pub const CHANNELS: [(u64, &str); 5] = [
    (VOTE, "vote"),
    (CERTIFICATE, "certificate"),
    (RESOLVER, "resolver"),
    (BACKFILL, "backfill"),
    (SHARDS, "shards"),
];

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
    pub nodes: Vec<Option<CodedNode>>,
    pub reporters: Vec<Vec<CodedReporter>>,
    /// Each member's send filter, kept across restarts.
    pub gates: Vec<Gate>,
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
        Self {
            context,
            oracle,
            validators,
            profile,
            timeouts: Timeouts::HOME,
            load,
            start,
            meter: Meter::default(),
            ledger: Ledger::default(),
            nodes: (0..n).map(|_| None).collect(),
            reporters: vec![Vec::new(); n],
            gates: (0..n).map(|_| Gate::default()).collect(),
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
            },
        )
        .await;
        self.reporters[i].push(node.reporter.clone());
        self.nodes[i] = Some(node);
    }

    /// Kills member `i` as `Sim::kill` does: every task under it has ended before this returns,
    /// and only its synced storage remains. `start` restarts it from that storage.
    pub async fn kill(&mut self, i: usize) {
        if let Some(node) = self.nodes[i].take() {
            let _ = node.kill().await;
            self.context
                .sleep(std::time::Duration::from_millis(1))
                .await;
        }
    }

    pub async fn start_all(&mut self) {
        for i in 0..self.validators.n() {
            self.start(i).await;
        }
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
            false,
        );
    }

    /// T10/T11's figures for blocks built in `[from, to)` (ms), with bytes counted over the
    /// meter's window.
    pub fn report(&self, from: u64, to: u64) -> Report {
        let n = self.validators.n();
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
        let mut upload: Vec<f64> = (0..n)
            .map(|i| CHANNELS.iter().map(|(c, _)| self.meter.rate(i, *c)).sum())
            .collect();
        upload.sort_by(f64::total_cmp);
        let channels = CHANNELS
            .iter()
            .map(|&(c, name)| {
                let mean = (0..n).map(|i| self.meter.rate(i, c)).sum::<f64>() / n as f64;
                (name, mean)
            })
            .collect();
        let views = built.iter().map(|(_, b)| b.view);
        let views = match (views.clone().min(), views.max()) {
            (Some(lo), Some(hi)) => hi - lo + 1,
            _ => 0,
        };
        Report {
            n,
            views,
            built: built.len(),
            final_blocks,
            payments,
            finality: Quantiles::of(&mut finality),
            delivery: Quantiles::of(&mut delivery),
            payment: Quantiles::of(&mut payment),
            upload_mean: upload.iter().sum::<f64>() / n as f64,
            upload_max: upload.last().copied().unwrap_or(0.0),
            channels,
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
    /// Views from the first to the last view in which a block was built in the window: those
    /// without a finalized block were nullified or skipped.
    pub views: u64,
    /// Blocks built in the window, and how many of them were finalized.
    pub built: usize,
    pub final_blocks: usize,
    pub payments: u64,
    /// Block finality: build to each validator's report of the finalization.
    pub finality: Quantiles,
    /// Build to marshal's delivery of the stored, finalized block at each validator.
    pub delivery: Quantiles,
    /// The payment-in-wallet proxy: payment arrival at the leader to marshal's delivery of its
    /// finalized block at each validator.
    pub payment: Quantiles,
    /// Bytes per second each validator sent, all channels: mean and largest.
    pub upload_mean: f64,
    pub upload_max: f64,
    /// Mean bytes per second per validator, by channel.
    pub channels: Vec<(&'static str, f64)>,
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
            "  upload Mbps      mean {:.2} max {:.2}",
            mbps(self.upload_mean),
            mbps(self.upload_max)
        )?;
        let channels: Vec<String> = self
            .channels
            .iter()
            .map(|(name, rate)| format!("{name} {:.3}", mbps(*rate)))
            .collect();
        write!(f, "  by channel Mbps  {}", channels.join(", "))?;
        Ok(())
    }
}
