//! One simulated validator: Commonware's real Simplex engine (voter, batcher, resolver, with
//! Patches 3 and 4) over Kestrel's `Scheme`, CW's mock application and reporter, and a block
//! store the B3 check reads.

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use commonware_consensus::simplex::Engine;
use commonware_consensus::simplex::config::{self, ForwardPolicy, SkipBudget, SkipPolicy};
use commonware_consensus::simplex::elector::{self, RoundRobin};
use commonware_consensus::simplex::kestrel_test;
use commonware_consensus::simplex::mocks::{application, relay, reporter};
use commonware_consensus::simplex::types::Finalization;
use commonware_consensus::types::{Epoch, Round, View, ViewDelta};
use commonware_cryptography::Sha256;
use commonware_p2p::simulated::Oracle;
use commonware_p2p::{Receiver, Sender};
use commonware_parallel::Sequential;
use commonware_runtime::buffer::paged::CacheRef;
use commonware_runtime::{
    Blob as _, Clock as _, Handle, Spawner as _, Storage as _, Supervisor as _, WriteOptions,
    deterministic,
};
use commonware_utils::channel::fallible::OneshotExt as _;
use commonware_utils::channel::oneshot;
use commonware_utils::{NZDuration, NZU16, NZUsize};
use futures::FutureExt as _;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::committee::Validators;
use crate::ledger::{D, Ledger};
use crate::observer::Observed;

pub type Elector = RoundRobin<Sha256>;
pub type Reporter<L = Elector, P = D> = reporter::Reporter<deterministic::Context, Scheme, L, P>;
pub type Relay = Arc<relay::Relay<D, ValidatorKey>>;

/// The leader configuration O-C6 pins: round robin, rotating terms (term length 1, no stall
/// timeout, no optimistic views). The mock application answers every handoff with `Wait`.
pub fn pinned_elector() -> Elector {
    RoundRobin::default()
}

/// Local timeouts (O-C6 "tuned from T8–T11"; not consensus rules).
#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    pub leader: Duration,
    pub certification: Duration,
    pub retry: Duration,
    /// CW's skip policy timeout; `None` disables skipping.
    pub skip: Option<Duration>,
    pub fetch: Duration,
    pub fetch_retry: Duration,
}

impl Timeouts {
    pub const HOME: Self = Self {
        leader: Duration::from_millis(1_000),
        certification: Duration::from_millis(1_500),
        retry: Duration::from_millis(2_000),
        skip: Some(Duration::from_secs(10)),
        fetch: Duration::from_secs(1),
        fetch_retry: Duration::from_millis(250),
    };
}

/// How one node is built.
pub struct Spec<'a, L> {
    pub validators: &'a Validators,
    /// The member whose key it votes with.
    pub index: usize,
    /// The node's ID in the ledger and in its storage names: the member index, except for the
    /// two halves of a twin, which share a key.
    pub node: usize,
    pub elector: L,
    pub epoch: Epoch,
    pub timeouts: Timeouts,
    pub relay: Relay,
    pub ledger: Ledger,
    /// The configured floor; genesis when `None`.
    pub floor: Option<Finalization<Scheme, D>>,
    /// How long storing a block takes before it is written (a slow disk); zero by default.
    pub certify_delay: Duration,
    /// The view from which the application refuses certification (`Refusal`).
    pub refuse: Refusal,
    /// The voter journal's write buffer. A small one sends each append to storage before its
    /// sync, as an operating system may write unsynced pages back (S5 P1).
    pub write_buffer: NonZeroUsize,
}

/// The voter journal's write buffer unless a scenario needs appends to reach storage unsynced.
pub const WRITE_BUFFER: NonZeroUsize = NZUsize!(1024 * 1024);

/// The view from which every node's application refuses certification, shared by the run's
/// nodes: the L3 recovery check by nullification (consensus spec "L3 recovery checks"). None by
/// default.
#[derive(Clone, Debug)]
pub struct Refusal(Arc<AtomicU64>);

impl Default for Refusal {
    fn default() -> Self {
        Self(Arc::new(AtomicU64::new(u64::MAX)))
    }
}

impl Refusal {
    /// Refuses certification of every view at or above `view`.
    pub fn from(&self, view: View) {
        self.0.store(view.get(), Ordering::Relaxed);
    }

    /// Certifies again.
    pub fn lift(&self) {
        self.0.store(u64::MAX, Ordering::Relaxed);
    }

    fn refuses(&self, view: View) -> bool {
        view.get() >= self.0.load(Ordering::Relaxed)
    }
}

/// A running node. Everything it runs (engine, application, block writes) is a descendant of
/// one task, so aborting that task stops all of it (CW runtime: "all tasks are supervised").
pub struct Node<L: elector::Config<Scheme> = Elector> {
    pub reporter: Reporter<L>,
    task: Handle<()>,
    ended: bool,
}

impl<L: elector::Config<Scheme>> Node<L> {
    /// Aborts the node and every task under it, as kill -9 ends a process. Returns the node's
    /// task handle; await it, then let the runtime run once more, before reopening its storage
    /// (`Sim::kill`).
    pub fn kill(self) -> Handle<()> {
        self.task.abort();
        self.task
    }

    /// Whether the node has stopped by itself: its engine ends as soon as any of its actors
    /// ends (CW `engine.rs`), and the node with it.
    pub fn stopped(&mut self) -> bool {
        if !self.ended {
            self.ended = (&mut self.task).now_or_never().is_some();
        }
        self.ended
    }
}

/// The voter partition of `node` in `epoch`.
pub fn partition(node: usize, epoch: Epoch) -> String {
    format!("voter-{node}-{}", epoch.get())
}

/// Starts the node `spec` describes on these channels.
pub fn start<L: elector::Config<Scheme>>(
    context: &deterministic::Context,
    oracle: &Oracle<ValidatorKey, deterministic::Context>,
    spec: Spec<'_, L>,
    vote: (
        impl Sender<PublicKey = ValidatorKey>,
        impl Receiver<PublicKey = ValidatorKey>,
    ),
    certificate: (
        impl Sender<PublicKey = ValidatorKey>,
        impl Receiver<PublicKey = ValidatorKey>,
    ),
    resolver: (
        impl Sender<PublicKey = ValidatorKey>,
        impl Receiver<PublicKey = ValidatorKey>,
    ),
) -> Node<L> {
    let Spec {
        validators,
        index,
        node,
        elector,
        epoch,
        timeouts,
        relay,
        ledger,
        floor,
        certify_delay,
        refuse,
        write_buffer,
    } = spec;
    let key = validators.keys[index].clone();
    let scheme = validators.scheme(index);
    let participants = validators.keys.clone().try_into().expect("committee keys");
    let context = context.child("validator").with_attribute("node", node);
    let reporter = Reporter::<L>::new(
        context.child("reporter"),
        reporter::Config {
            participants,
            scheme: scheme.clone(),
            elector: elector.clone(),
        },
    );
    let observed = Observed {
        inner: reporter.clone(),
        ledger: ledger.clone(),
        node,
        me: u32::try_from(index).expect("member index"),
    };
    let blocker = oracle.control(key.clone());
    let task = context.child("node").spawn(move |context| async move {
        let (actor, mailbox) = application::Application::new(
            context.child("application"),
            application::Config::<Sha256, _> {
                relay,
                me: key,
                propose_latency: (10.0, 5.0),
                verify_latency: (10.0, 5.0),
                certify_latency: (10.0, 5.0),
                should_certify: application::Certifier::Controlled(store_then_certify(
                    &context,
                    node,
                    ledger,
                    certify_delay,
                    refuse,
                )),
            },
        );
        let _application = actor.start();
        let engine = Engine::new(
            context.child("engine"),
            config::Config {
                scheme,
                elector,
                blocker,
                automaton: mailbox.clone(),
                relay: mailbox,
                reporter: observed,
                strategy: Sequential,
                partition: partition(node, epoch),
                mailbox_size: NZUsize!(1024),
                epoch,
                floor: floor.map_or_else(
                    || config::Floor::Genesis(application::genesis::<Sha256>(epoch)),
                    config::Floor::Finalized,
                ),
                leader_timeout: timeouts.leader,
                certification_timeout: timeouts.certification,
                timeout_retry: timeouts.retry,
                fetch_timeout: NZDuration!(timeouts.fetch),
                fetch_retry_delay: timeouts.fetch_retry,
                view_retention: ViewDelta::new(10),
                skip: timeouts
                    .skip
                    .map_or(SkipPolicy::Disabled, |timeout| SkipPolicy::Enabled {
                        timeout,
                        budget: SkipBudget::Participants,
                    }),
                replay_buffer: NZUsize!(1024 * 1024),
                write_buffer,
                page_cache: CacheRef::new(NZU16!(1024), NZUsize!(10)),
                forward: ForwardPolicy::Disabled,
                track_historical_votes: false,
            },
        );
        // When the engine ends, so does this task, and the runtime aborts the application.
        let _ = engine.start(vote, certificate, resolver).await;
    });
    Node {
        reporter,
        task,
        ended: false,
    }
}

/// B3's application side: certification succeeds only after the block is written and synced
/// to this node's block store, and the ledger learns of it only then. `context` is the node
/// task's, so a kill aborts a write in progress. A view `refuse` covers fails certification.
///
/// The ledger marks a block as being certified when certification is asked for, and as being
/// written only once its write starts. Patch 5's crash
/// points (H5) halt the write for good, for a kill there: before the write starts
/// (`block-write-before`), after the write and before its sync (`block-write-after`), and after
/// the sync, before certification is answered (`block-sync-after`).
fn store_then_certify(
    context: &deterministic::Context,
    node: usize,
    ledger: Ledger,
    delay: Duration,
    refuse: Refusal,
) -> Box<dyn Fn(Round, D, oneshot::Sender<bool>) + Send> {
    let context = context.child("blocks");
    Box::new(move |round, payload, response| {
        if refuse.refuses(round.view()) {
            response.send_lossy(false);
            return;
        }
        let ledger = ledger.clone();
        ledger.certifying(node, payload);
        let signer = u32::try_from(node).ok();
        context.child("store").spawn(move |context| async move {
            context.sleep(delay).await;
            let (blob, _) = context
                .open(&format!("blocks-{node}"), payload.as_ref())
                .await
                .expect("open block blob");
            let halt = |point| block_point(signer, point, &ledger, node, payload);
            halt("block-write-before").await;
            ledger.writing(node, payload);
            blob.write_at(0, payload.as_ref().to_vec(), WriteOptions::default())
                .await
                .expect("write block");
            halt("block-write-after").await;
            blob.sync().await.expect("sync block");
            drop(blob);
            ledger.synced(node, payload);
            halt("block-sync-after").await;
            response.send_lossy(true);
        });
    })
}

/// Halts for good if `signer` is armed at the block store's `point` (Patch 5, H5), first telling
/// the ledger which block it was storing.
async fn block_point(
    signer: Option<u32>,
    point: &'static str,
    ledger: &Ledger,
    node: usize,
    payload: D,
) {
    if kestrel_test::halt(signer, point) {
        ledger.halted_block(node, point, payload);
        std::future::pending::<()>().await;
    }
}

#[cfg(test)]
mod tests {
    use commonware_consensus::simplex::elector::{Elector as _, Terms};
    use commonware_utils::ordered::Set;

    use super::*;

    /// O-C6: the harness builds every engine with the pinned leader configuration: round robin
    /// with rotating terms (term length 1, no stall timeout, no optimistic views). The mock
    /// application answers every handoff request with `Wait` unless a test changes it, and no
    /// scenario does.
    #[test]
    fn engine_config_is_pinned() {
        let validators = Validators::equal(4);
        let participants: Set<ValidatorKey> = validators.keys.clone().try_into().expect("keys");
        let elector = <Elector as elector::Config<Scheme>>::build(pinned_elector(), &participants);
        assert_eq!(elector.terms(), Terms::rotating());
    }
}
