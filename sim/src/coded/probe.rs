//! What the sim sees of each coded member, shared by every member of a run (decision 0048):
//! the engine's tap (Simplex's reports and marshal's deliveries) and the store's charge (each
//! request's executed blocks and new commit). From them it records, for the checks and the
//! measurements:
//! - each finalized block as its leader built it: view, leader, timestamp, the arrival of each
//!   transfer it carries, and its parent (M3; `meter.rs`), from the block's own bytes;
//! - when each member reported each certificate (T9's view ends), each finalization (T11) and
//!   each notarization (decision 0042's deadline misses), and delivered each block;
//! - each member's commits, blocks delivered again at or below its committed height (G5), and a
//!   held commit (a crash between the commit and marshal's acknowledgement).
//!
//! The charge is decision 0042's: `executed` per block the store executed and `commit` per new
//! commit, cached or executed.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use commonware_consensus::simplex::types::Activity;
use commonware_consensus::{CertifiableBlock as _, Reporter as _, Viewable as _};
use commonware_cryptography::Digestible as _;
use commonware_runtime::{Clock as _, deterministic};
use commonware_utils::sync::Mutex;
use kestrel_execution::store::Published;
use kestrel_node::store::{Charge, Work};
use kestrel_node::tap::{Reports, Tap};
use kestrel_protocol::block::Block as Raw;

use crate::coded::Block;
use crate::coded::votes::Votes;
use crate::ledger::Ledger;
use crate::load::Arrivals;
use crate::meter::{Built, Meter, ms};
use crate::observer::Observed;

/// Decision 0042's measured costs, in simulated time.
#[derive(Clone, Copy, Debug)]
pub struct Costs {
    pub executed: Duration,
    pub commit: Duration,
}

impl Costs {
    /// 112 ms per executed block and 35 ms per committed delivery (decision 0042).
    pub const MEASURED: Self = Self {
        executed: Duration::from_millis(112),
        commit: Duration::from_millis(35),
    };
}

#[derive(Default)]
struct Inner {
    /// (node, view) → when the node reported the view's notarization (ms).
    notarized: BTreeMap<(usize, u64), u64>,
    /// (node, view) → when the node reported the view's finalization.
    finalized: BTreeMap<(usize, u64), SystemTime>,
    /// (node, view) → when the node entered the view: its first report that the view before
    /// was certified, nullified or finalized (CW `voter/state.rs`, `enter_view`'s callers).
    entered: BTreeMap<(usize, u64), SystemTime>,
    /// node → (view, block, when) of each certification it reported, in order, restarts
    /// included.
    certified: BTreeMap<usize, Vec<(u64, crate::ledger::D, u64)>>,
    /// node → when its store executed blocks (ms) and how many, once per charge that executed
    /// any.
    executed: BTreeMap<usize, Vec<(u64, u64)>>,
    /// node → (when, height) of each new commit.
    commits: BTreeMap<usize, Vec<(u64, u64)>>,
    /// node → heights marshal delivered again at or below its committed height.
    redelivered: BTreeMap<usize, Vec<u64>>,
    /// A member and a height whose commit is never acknowledged, and whether it happened.
    hold: Option<(usize, u64)>,
    held: bool,
}

/// One run's probes.
#[derive(Clone)]
pub struct Probe {
    context: Arc<deterministic::Context>,
    pub meter: Meter,
    pub ledger: Ledger<crate::coded::Commit>,
    pub votes: Votes,
    pub arrivals: Arrivals,
    /// The charge, when the run pays decision 0042's costs.
    pub costs: Option<Costs>,
    /// Each validator's key, for the leader of each block.
    keys: Arc<Vec<kestrel_consensus::key::ValidatorKey>>,
    inner: Arc<Mutex<Inner>>,
}

impl Probe {
    pub fn new(
        context: deterministic::Context,
        keys: Vec<kestrel_consensus::key::ValidatorKey>,
        meter: Meter,
        ledger: Ledger<crate::coded::Commit>,
        votes: Votes,
        arrivals: Arrivals,
    ) -> Self {
        Self {
            context: Arc::new(context),
            meter,
            ledger,
            votes,
            arrivals,
            costs: None,
            keys: Arc::new(keys),
            inner: Arc::default(),
        }
    }

    fn now(&self) -> u64 {
        ms(self.context.current())
    }

    /// Member `node`'s tap: its reports reach `reporter` through the ledger (`Observed`).
    pub fn tap(
        &self,
        node: usize,
        reporter: Observed<crate::coded::node::Elector, crate::coded::Commit>,
        published: Published,
    ) -> Tap {
        let activity = {
            let probe = self.clone();
            Arc::new(move |activity: &Reports| probe.reported(node, &reporter, activity))
        };
        let delivered = {
            let probe = self.clone();
            Arc::new(move |block: &Block| probe.delivered(node, block, &published))
        };
        Tap {
            activity,
            delivered,
        }
    }

    fn reported(
        &self,
        node: usize,
        reporter: &Observed<crate::coded::node::Elector, crate::coded::Commit>,
        activity: &Reports,
    ) {
        let view = activity.view().get();
        match activity {
            Activity::Notarization(_) => {
                self.votes.ended(node, view);
                let now = self.now();
                self.inner
                    .lock()
                    .notarized
                    .entry((node, view))
                    .or_insert(now);
            }
            Activity::Certification(n) => {
                let now = self.now();
                let block = n.proposal.payload.block();
                let mut inner = self.inner.lock();
                let at = self.context.current();
                inner.entered.entry((node, view + 1)).or_insert(at);
                inner
                    .certified
                    .entry(node)
                    .or_default()
                    .push((view, block, now));
            }
            Activity::Nullification(_) => {
                self.votes.ended(node, view);
                let now = self.context.current();
                let mut inner = self.inner.lock();
                inner.entered.entry((node, view + 1)).or_insert(now);
            }
            Activity::Finalization(f) => {
                self.votes.ended(node, view);
                {
                    let now = self.context.current();
                    let mut inner = self.inner.lock();
                    inner.finalized.entry((node, view)).or_insert(now);
                    inner.entered.entry((node, view + 1)).or_insert(now);
                }
                self.meter
                    .finalized(node, f.proposal.payload.block(), self.context.current());
            }
            _ => {}
        }
        reporter.clone().report(activity.clone());
    }

    fn delivered(&self, node: usize, block: &Block, published: &Published) {
        let digest = block.digest();
        self.meter.delivered(node, digest, self.context.current());
        let header = block.header();
        if header.height == 0 {
            return;
        }
        if header.height <= published.tip().header.height {
            let mut inner = self.inner.lock();
            inner
                .redelivered
                .entry(node)
                .or_default()
                .push(header.height);
        }
        let context = block.context();
        let view = context.round.view().get();
        let by = self
            .keys
            .iter()
            .position(|k| *k == context.leader)
            .unwrap_or(usize::MAX);
        let txs = Raw::decode(block.bytes())
            .map(|raw| raw.txs)
            .unwrap_or_default();
        let arrivals = {
            let arrivals = self.arrivals.lock();
            txs.iter()
                .filter_map(|tx| arrivals.get(&tx.id()).copied())
                .collect()
        };
        let first_sends = txs.iter().filter(|tx| tx.keys.is_some()).count();
        self.ledger
            .record_parent(digest, (context.round.view(), header.parent));
        self.meter.contents(
            digest,
            Built {
                view,
                by,
                at: header.timestamp_ms,
                height: header.height,
                payments: u32::try_from(txs.len()).unwrap_or(u32::MAX),
                first_sends: u32::try_from(first_sends).unwrap_or(u32::MAX),
                arrivals,
            },
        );
    }

    /// Member `node`'s charge: records each new commit, holds one if asked, and pays the
    /// run's costs.
    pub fn charge(&self, node: usize) -> Charge {
        let probe = self.clone();
        Arc::new(move |work: Work| {
            let mut wait = Duration::ZERO;
            if let Some(costs) = probe.costs {
                wait += costs.executed * u32::try_from(work.executed).unwrap_or(u32::MAX);
                if work.committed.is_some() {
                    wait += costs.commit;
                }
            }
            let mut hold = false;
            if work.executed > 0 {
                let now = probe.now();
                probe
                    .inner
                    .lock()
                    .executed
                    .entry(node)
                    .or_default()
                    .push((now, work.executed));
            }
            if let Some(height) = work.committed {
                let now = probe.now();
                let mut inner = probe.inner.lock();
                inner.commits.entry(node).or_default().push((now, height));
                if inner.hold == Some((node, height)) {
                    inner.held = true;
                    hold = true;
                }
            }
            let sleep = probe.context.sleep(wait);
            Box::pin(async move {
                sleep.await;
                if hold {
                    futures::future::pending::<()>().await;
                }
            })
        })
    }

    /// From now on, `node`'s commit of `height` is never acknowledged: its store's writer stays
    /// in the charge, and marshal waits (a crash between `deliver` and the acknowledgement).
    pub fn hold(&self, hold: Option<(usize, u64)>) {
        self.inner.lock().hold = hold;
    }

    pub fn held(&self) -> bool {
        self.inner.lock().held
    }

    /// The heights marshal delivered to `node` again, at or below its committed height.
    pub fn redelivered(&self, node: usize) -> Vec<u64> {
        self.inner
            .lock()
            .redelivered
            .get(&node)
            .cloned()
            .unwrap_or_default()
    }

    /// When `node` reported the notarization of `view`, if it did.
    pub fn notarized(&self, node: usize) -> BTreeMap<u64, u64> {
        let inner = self.inner.lock();
        inner
            .notarized
            .iter()
            .filter(|((n, _), _)| *n == node)
            .map(|(&(_, view), &at)| (view, at))
            .collect()
    }

    /// When `node` reported the finalization of `view`, if it did.
    pub fn finalized_at(&self, node: usize, view: u64) -> Option<SystemTime> {
        self.inner.lock().finalized.get(&(node, view)).copied()
    }

    /// When `node` entered `view`, if it reported leaving the view before.
    pub fn entered_at(&self, node: usize, view: u64) -> Option<SystemTime> {
        self.inner.lock().entered.get(&(node, view)).copied()
    }

    /// Each certification `node` reported: (view, block, when), in order.
    pub fn certified(&self, node: usize) -> Vec<(u64, crate::ledger::D, u64)> {
        self.inner
            .lock()
            .certified
            .get(&node)
            .cloned()
            .unwrap_or_default()
    }

    /// When `node`'s store executed blocks (ms): once per store request that executed any.
    pub fn executed(&self, node: usize) -> Vec<u64> {
        self.executions(node)
            .into_iter()
            .map(|(at, _)| at)
            .collect()
    }

    /// Each store request of `node`'s that executed blocks: (when in ms, how many). A
    /// certification's count less one is its rebuild depth (execution AP5).
    pub fn executions(&self, node: usize) -> Vec<(u64, u64)> {
        self.inner
            .lock()
            .executed
            .get(&node)
            .cloned()
            .unwrap_or_default()
    }

    /// `node`'s committed height at `at` (ms), from its commits.
    pub fn committed_at(&self, node: usize, at: u64) -> u64 {
        let inner = self.inner.lock();
        inner
            .commits
            .get(&node)
            .and_then(|c| {
                c.iter()
                    .take_while(|(t, _)| *t <= at)
                    .map(|(_, h)| *h)
                    .max()
            })
            .unwrap_or(0)
    }
}
