//! One simulated run: the network, the committee, the nodes, and the checks every scenario
//! ends with (consensus spec "Checked in every scenario").

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use commonware_consensus::Monitor as _;
use commonware_consensus::simplex::elector;
use commonware_consensus::simplex::mocks::relay;
use commonware_consensus::simplex::types::Finalization;
use commonware_consensus::types::{Epoch, View};
use commonware_p2p::simulated::Oracle;
use commonware_runtime::{Blob as _, Storage as _, WriteOptions, deterministic};
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::committee::Validators;
use crate::ledger::{D, Ledger};
use crate::network::{self, Home};
use crate::node::{self, Node, Relay, Reporter, Timeouts};

pub const EPOCH: Epoch = Epoch::new(1);

/// A deterministic runtime on `seed` that fails the test after `limit` of simulated time. A
/// panic in any task fails the run, as `catch_panics = false` stops a node.
pub fn runner(seed: u64, limit: Duration) -> deterministic::Runner {
    deterministic::Runner::new(
        deterministic::Config::new()
            .with_seed(seed)
            .with_timeout(Some(limit)),
    )
}

/// As `runner`, but a panicking task ends alone (its handle returns an error), so a scenario
/// can watch one node stop while the rest continue (T13). A panic in the scenario itself still
/// fails the run.
pub fn runner_catching(seed: u64, limit: Duration) -> deterministic::Runner {
    deterministic::Runner::new(
        deterministic::Config::new()
            .with_seed(seed)
            .with_timeout(Some(limit))
            .with_catch_panics(true),
    )
}

pub struct Sim {
    pub context: deterministic::Context,
    pub oracle: Oracle<ValidatorKey, deterministic::Context>,
    pub validators: Validators,
    pub profile: Home,
    pub timeouts: Timeouts,
    pub ledger: Ledger,
    pub relay: Relay,
    pub nodes: Vec<Option<Node>>,
    /// Every reporter a node has had, across restarts, for the final checks.
    pub reporters: Vec<Vec<Reporter>>,
    /// The configured floor every node starts from; genesis when `None`.
    pub floor: Option<Finalization<Scheme, D>>,
    /// How long storing a block takes on every node (`node::Spec::certify_delay`).
    pub certify_delay: Duration,
}

impl Sim {
    /// Starts the network with every link up; no node runs yet.
    pub async fn new(
        context: deterministic::Context,
        validators: Validators,
        profile: Home,
    ) -> Self {
        Self::with_outsiders(context, validators, profile, &[]).await
    }

    /// As `new`, with non-member peers on the network (linked by the caller).
    pub async fn with_outsiders(
        context: deterministic::Context,
        validators: Validators,
        profile: Home,
        outsiders: &[ValidatorKey],
    ) -> Self {
        let oracle = network::start(&context, &validators.keys, outsiders).await;
        profile.apply(&oracle, &validators.keys).await;
        let n = validators.n();
        Self {
            context,
            oracle,
            validators,
            profile,
            timeouts: Timeouts::HOME,
            ledger: Ledger::default(),
            relay: Arc::new(relay::Relay::new()),
            nodes: (0..n).map(|_| None).collect(),
            reporters: vec![Vec::new(); n],
            floor: None,
            certify_delay: Duration::ZERO,
        }
    }

    /// Starts member `i`; the ledger watches its vote channel.
    pub async fn start(&mut self, i: usize) {
        self.start_node(i, true).await;
    }

    /// Starts member `i` without watching its vote channel, so the ledger sees its votes only
    /// where the node itself reports them (the harness self-tests).
    pub async fn start_unwatched(&mut self, i: usize) {
        self.start_node(i, false).await;
    }

    async fn start_node(&mut self, i: usize, watched: bool) {
        let channels = network::register(&self.oracle, &self.validators.keys[i]).await;
        let vote = self.ledger.watch(i, channels.vote, watched);
        let node = node::start(
            &self.context,
            &self.oracle,
            node::Spec {
                validators: &self.validators,
                index: i,
                node: i,
                elector: node::pinned_elector(),
                epoch: EPOCH,
                timeouts: self.timeouts,
                relay: self.relay.clone(),
                ledger: self.ledger.clone(),
                floor: self.floor.clone(),
                certify_delay: self.certify_delay,
            },
            vote,
            channels.certificate,
            channels.resolver,
        );
        self.reporters[i].push(node.reporter.clone());
        self.nodes[i] = Some(node);
    }

    /// Kills member `i` as kill -9 would.
    pub async fn kill(&mut self, i: usize) {
        if let Some(node) = self.nodes[i].take() {
            node.kill();
        }
    }

    /// The durable contents of member `i`'s voter journal, blob by blob: what a copy of its
    /// data directory would hold.
    pub async fn snapshot_journal(&self, i: usize) -> Vec<(Vec<u8>, Vec<u8>)> {
        let partition = node::partition(i, EPOCH);
        let names = self.context.scan(&partition).await.expect("scan journal");
        names
            .into_iter()
            .map(|name| {
                let bytes = self
                    .context
                    .logical_blob(&partition, &name)
                    .expect("journal blob");
                (name, bytes)
            })
            .collect()
    }

    /// Replaces member `i`'s voter journal with `snapshot`. The member must not be running.
    pub async fn restore_journal(&self, i: usize, snapshot: &[(Vec<u8>, Vec<u8>)]) {
        assert!(self.nodes[i].is_none(), "restore a stopped member only");
        let partition = node::partition(i, EPOCH);
        self.context
            .remove(&partition, None)
            .await
            .expect("remove journal");
        for (name, bytes) in snapshot {
            let (blob, _) = self
                .context
                .open(&partition, name)
                .await
                .expect("open blob");
            blob.write_at(0, bytes.clone(), WriteOptions::default())
                .await
                .expect("write blob");
            blob.sync().await.expect("sync blob");
        }
    }

    pub async fn start_all(&mut self) {
        for i in 0..self.validators.n() {
            self.start(i).await;
        }
    }

    /// The running reporter of member `i`.
    pub fn reporter(&self, i: usize) -> &Reporter {
        &self.nodes[i].as_ref().expect("node running").reporter
    }

    /// Waits until each of `members` has finalized `view` or later.
    pub async fn finalized(&self, members: &[usize], view: View) {
        for &i in members {
            let mut reporter = self.reporter(i).clone();
            let (mut latest, mut monitor) = reporter.subscribe().await;
            while latest < view {
                latest = monitor.recv().await.expect("reporter closed");
            }
        }
    }

    /// The highest view `i` has finalized.
    pub fn last_finalized(&self, i: usize) -> View {
        self.reporter(i)
            .finalizations
            .lock()
            .keys()
            .max()
            .copied()
            .unwrap_or(View::zero())
    }

    /// The checks every scenario ends with. `byzantine` members are exempt from the per-node
    /// checks; their votes still count toward what honest nodes saw.
    pub fn check(&self, byzantine: &[usize]) {
        let reporters = self.reporters.iter().flatten();
        check_run(reporters, &self.ledger, |i| !byzantine.contains(&i));
    }
}

/// The checks every scenario ends with (consensus spec "Checked in every scenario"), over the
/// reporters of the nodes whose views count and the run's ledger. Nodes for which `honest` is
/// false are exempt from the ledger's per-node checks.
pub fn check_run<'a, L: elector::Config<Scheme> + 'a>(
    reporters: impl IntoIterator<Item = &'a Reporter<L>>,
    ledger: &Ledger,
    honest: impl Fn(usize) -> bool,
) {
    // No two different blocks finalized at one view, and the finalized chain never skips a
    // finalized view (consensus spec M3, checked on every node's finalizations). Every
    // certificate a node accepted passes V5 against the committee.
    let mut finalized: BTreeMap<View, (D, View)> = BTreeMap::new();
    for reporter in reporters {
        assert_eq!(
            *reporter.invalid_certificates.lock(),
            0,
            "a node accepted a certificate V5 rejects"
        );
        for (view, (finalization, _)) in reporter.finalizations.lock().iter() {
            let entry = (finalization.proposal.payload, finalization.proposal.parent);
            let prior = finalized.insert(*view, entry);
            assert!(
                prior.is_none_or(|p| p == entry),
                "two blocks finalized at view {view}"
            );
        }
    }
    let views: Vec<_> = finalized.iter().collect();
    for pair in views.windows(2) {
        let (low, _) = pair[0];
        let (high, (_, parent)) = pair[1];
        assert!(
            parent >= low,
            "finalized view {high} skips finalized view {low}"
        );
    }
    assert!(
        !finalized.is_empty(),
        "nothing finalized: the run is vacuous"
    );

    // No honest node released two votes that conflict under D4.
    let conflicts: Vec<_> = ledger
        .conflicts()
        .into_iter()
        .filter(|c| usize::try_from(c.signer).is_ok_and(&honest))
        .collect();
    assert!(conflicts.is_empty(), "honest D4 conflicts: {conflicts:?}");

    // No finalize released before its block was synced (B3).
    let early: Vec<_> = ledger
        .unsynced_finalizes()
        .into_iter()
        .filter(|(i, _)| honest(*i))
        .collect();
    assert!(
        early.is_empty(),
        "finalize released before its block was synced: {early:?}"
    );
}
