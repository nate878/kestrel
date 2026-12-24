//! T10/T11's measurements over a window of a coded run (split from `run.rs`, M1 PR 7b).

use std::collections::BTreeMap;
use std::fmt;

use crate::coded::run::{CHANNELS, Coded};
use crate::meter::percentile;

impl Coded {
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
        let mut first_sends = 0u64;
        let mut unreported = Vec::new();
        for (block, b) in &built {
            let reached = (0..n).filter_map(|i| self.meter.finalized_at(i, block));
            let at: Vec<u64> = reached.map(|t| t.saturating_sub(b.at)).collect();
            if at.is_empty() {
                continue;
            }
            final_blocks += 1;
            payments += u64::from(b.payments);
            first_sends += u64::from(b.first_sends);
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
            first_sends,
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
    /// How many of `payments` carry their sender's keys: accounts' first sends.
    pub first_sends: u64,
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
    /// The payment-in-wallet proxy: from the client's send to marshal's delivery of its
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
            "n={} views {} blocks built {} finalized {} payments {} ({} first sends)",
            self.n, self.views, self.built, self.final_blocks, self.payments, self.first_sends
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
