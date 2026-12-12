//! One simulated run: the network, the committee, the nodes, and the checks every scenario
//! ends with (consensus spec "Checked in every scenario").

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use commonware_consensus::Monitor as _;
use commonware_consensus::simplex::elector;
use commonware_consensus::simplex::mocks::{application, relay};
use commonware_consensus::simplex::types::Finalization;
use commonware_consensus::types::{Epoch, View};
use commonware_cryptography::Sha256;
use commonware_p2p::simulated::Oracle;
use commonware_runtime::{Blob as _, Clock as _, Storage as _, WriteOptions, deterministic};
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::committee::Validators;
use crate::filter::Inbound;
use crate::finality::chain_violation;
use crate::ledger::{D, Ledger, Payload};
use crate::network::{self, Home};
use crate::node::{self, Node, Refusal, Relay, Reporter, Timeouts};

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
    /// The view from which every node refuses certification (`node::Refusal`).
    pub refuse: Refusal,
    /// Each member's inbound filter, kept across restarts.
    pub inbound: Vec<Inbound>,
    /// The voter journal's write buffer (`node::Spec::write_buffer`).
    pub write_buffer: NonZeroUsize,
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
        let ledger = Ledger::<D>::default();
        let relay: Relay = Arc::new(relay::Relay::new());
        ledger.observe_relay(&relay);
        Self {
            context,
            oracle,
            validators,
            profile,
            timeouts: Timeouts::HOME,
            ledger,
            relay,
            nodes: (0..n).map(|_| None).collect(),
            reporters: vec![Vec::new(); n],
            floor: None,
            certify_delay: Duration::ZERO,
            refuse: Refusal::default(),
            inbound: (0..n).map(|_| Inbound::default()).collect(),
            write_buffer: node::WRITE_BUFFER,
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
        let (sender, receiver) = self.ledger.watch(i, channels.vote, watched);
        let keys = &self.validators.keys;
        let vote = (sender, self.inbound[i].wrap(receiver, keys, true));
        let (sender, receiver) = channels.certificate;
        let certificate = (sender, self.inbound[i].wrap(receiver, keys, false));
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
                refuse: self.refuse.clone(),
                write_buffer: self.write_buffer,
            },
            vote,
            certificate,
            channels.resolver,
        );
        self.reporters[i].push(node.reporter.clone());
        self.nodes[i] = Some(node);
    }

    /// Kills member `i` as kill -9 would, and waits until nothing of it runs. Aborting the
    /// node's task aborts every task under it; each aborted task ends at its next poll, which
    /// the deterministic runtime makes before it advances the clock. So once the node's task has
    /// ended and one tick has passed, no task of the old node holds a handle or can write.
    pub async fn kill(&mut self, i: usize) {
        if let Some(node) = self.nodes[i].take() {
            let _ = node.kill().await;
            self.context.sleep(Duration::from_millis(1)).await;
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

    /// The highest view in which member `i` sent a vote; zero if none.
    pub fn voted_view(&self, i: usize) -> View {
        let views = self.ledger.views_voted(i);
        views.into_iter().max().unwrap_or(View::zero())
    }

    /// Polls `done` every 100 ms of simulated time; fails the run with `what` if `limit` passes
    /// first.
    pub async fn wait(&self, limit: Duration, what: &str, done: impl Fn(&Self) -> bool) {
        let step = Duration::from_millis(100);
        let mut waited = Duration::ZERO;
        while !done(self) {
            assert!(waited < limit, "{what}: not within {limit:?}");
            self.context.sleep(step).await;
            waited += step;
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

    /// The blocks every node starts from, with their views: genesis at view 0, and the
    /// configured floor at its view.
    pub fn roots(&self) -> BTreeMap<D, View> {
        let mut roots = BTreeMap::from([(application::genesis::<Sha256>(EPOCH), View::zero())]);
        roots.extend(
            self.floor
                .as_ref()
                .map(|f| (f.proposal.payload, f.proposal.round.view())),
        );
        roots
    }

    /// The checks every scenario ends with. `byzantine` members are exempt from the per-node
    /// checks. Every node the scenario still holds must be running: one that stopped by itself
    /// fails the run (a scenario that expects a stop takes the node out first, as T13 does).
    pub fn check(&mut self, byzantine: &[usize]) {
        for (i, node) in self.nodes.iter_mut().enumerate() {
            if let Some(node) = node {
                assert!(!node.stopped(), "node {i} stopped during the run");
            }
        }
        let honest = |i: usize| !byzantine.contains(&i);
        let reporters = self
            .reporters
            .iter()
            .enumerate()
            .filter(|(i, _)| honest(*i))
            .flat_map(|(_, r)| r);
        check_run(reporters, &self.ledger, honest, &self.roots());
    }
}

/// The checks every scenario ends with (consensus spec "Checked in every scenario"), over the
/// reporters of the honest nodes and the run's ledger; `honest` says which node IDs count.
/// B3 judges each finalize at release against the node's synced block store: the mock
/// application's (`node.rs`), or marshal's on the coded stack (`coded/durable.rs`).
pub fn check_run<'a, L: elector::Config<Scheme> + 'a, P: Payload + 'a>(
    reporters: impl IntoIterator<Item = &'a Reporter<L, P>>,
    ledger: &Ledger<P>,
    honest: impl Fn(usize) -> bool,
    roots: &BTreeMap<D, View>,
) {
    // Every vote and certificate an honest node's engine reported passes the scheme's checks
    // (V4, V5): CW's mock reporter re-verifies each one.
    for reporter in reporters {
        reporter.assert_no_invalid();
    }

    // M3: every block an honest node finalized, at every report, lies on one chain.
    let finalized: Vec<_> = ledger
        .finalized()
        .into_iter()
        .filter(|(node, _, _)| honest(*node))
        .map(|(node, view, payload)| (node, view, payload.block()))
        .collect();
    assert!(
        !finalized.is_empty(),
        "nothing finalized: the run is vacuous"
    );
    let violation = chain_violation(&finalized, &ledger.parents(), roots);
    assert!(violation.is_none(), "M3: {violation:?}");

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
