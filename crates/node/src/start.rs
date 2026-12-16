//! Starting a node (network D2), in order:
//! 1. G4's `Store::open`, which never creates anything;
//! 2. the stores' chain ID against the configured genesis (D2);
//! 3. for a voter, K1 (requirement 9): a retired key stops the node with its reason's message.
//!    The voter's record is opened before step 1, so a missing record stops it before G4;
//! 4. AP6's start: the synced entry's finalization is decoded here, and [`floor`] picks the
//!    newer of it and marshal's newest, which the engine reads from marshal's archive;
//! 5. the record's task, which writes BINDING for each epoch the cell rises to (K3);
//! 6. the retention task: R3's pruning to RT0's hour, with an alarm when the cap raises b.

use crate::block::Commit;
use crate::own_votes::EpochCell;
use crate::store::{Fatal, MaybeCharge, StoreTask};
pub use crate::sync::begin::Begin;
use crate::sync::begin::join;
use commonware_codec::{Copying, Decode as _};
use commonware_consensus::simplex::types::Finalization;
use commonware_parallel::Strategy;
use commonware_runtime::telemetry::metrics::{Counter, MetricsExt as _};
use commonware_runtime::{Clock, Handle, Metrics, Spawner, Supervisor};
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::channel::oneshot;
use core::fmt;
use core::time::Duration;
use futures::future::{self, Either};
use kestrel_consensus::committee::MAX_ADMITTED;
use kestrel_consensus::finalization::FINALIZATION_MAX;
use kestrel_consensus::scheme::Scheme;
use kestrel_crypto::composite::CompositeSigningKey;
use kestrel_crypto::context::ChainId;
use kestrel_execution::ledger::validity::{Chain, SPACING_MS};
use kestrel_execution::state::Layout;
use kestrel_execution::store::Store;
use kestrel_protocol::genesis::{Genesis, chain_id};
use kestrel_protocol::header::HeaderM1;
use kestrel_signer::{Reason, Record, Startup};
use rand_core::CryptoRng;
use std::pin::pin;

/// A finalization as Simplex and marshal take it.
pub type Finalized = Finalization<Scheme, Commit>;

/// RT0's hour, in heights: BV1 spaces blocks at least `SPACING_MS` apart, so this many heights
/// below the tip span at least an hour (decision 0045).
pub const RT0_HEIGHTS: u64 = 3_600_000 / SPACING_MS;

/// How often the retention task asks the store to prune. The store prunes at most once per
/// period (R3), so a call between periods writes nothing.
pub const PRUNE_EVERY: Duration = Duration::from_secs(60);

/// What the node starts with.
pub struct Config<T, S> {
    /// Where the stores are (provisioned by `kestrel devnet init` or the setup wizard).
    pub layout: Layout<T, S>,
    /// The genesis body's bytes: the chain ID is their hash (protocol, Genesis).
    pub genesis: Vec<u8>,
    /// Whether this node votes, and so has a signer record (decision 0040, D-5).
    pub votes: bool,
    /// The sim's execution-time charge (decision 0041, D-2); `None` in a release build.
    pub charge: MaybeCharge,
    /// Whether the stores are provisioned or synced from a peer (decision 0053, D-5).
    pub begin: Begin,
}

/// Why the node does not start, or stopped.
#[derive(Debug)]
pub enum Stop {
    /// G4: the stores are missing, damaged or unreadable. Nothing was created.
    Store(kestrel_execution::store::Error),
    /// The configured genesis is not a genesis body the node accepts.
    Genesis(String),
    /// The stores hold another chain (D2).
    OtherChain { stored: ChainId, expected: ChainId },
    /// What start read back is corrupt.
    Corrupt(String),
    /// The signer record is missing, damaged or could not be written.
    Signer(kestrel_signer::Error),
    /// K1 step 0: the record's key is not bound to a chain yet (signer K7). It is kept.
    Unbound,
    /// K1 retired the key (K5 has run).
    Retired(Reason),
    /// The store stopped while the node ran.
    Fatal(Fatal),
    /// The syncing start's resolver stopped or refused a request (D-5).
    Sync(String),
    /// The devnet configuration or a network could not be used (network D2, PS2).
    Network(String),
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(e) => write!(f, "cannot open the node's stores: {e}"),
            Self::Genesis(e) => write!(f, "the genesis file is invalid: {e}"),
            Self::OtherChain { stored, expected } => write!(
                f,
                "the stores hold chain {} but the genesis file is chain {}",
                hex(&stored.0),
                hex(&expected.0)
            ),
            Self::Corrupt(e) => write!(f, "the node's data is corrupt: {e}"),
            Self::Signer(e) => write!(f, "{e}"),
            // K5's message, exactly.
            Self::Unbound => f.write_str("this key is not bound to a chain yet"),
            Self::Retired(reason) => write!(f, "{reason}"),
            Self::Fatal(e) => write!(f, "{e}"),
            Self::Sync(e) => write!(f, "the syncing start failed: {e}"),
            Self::Network(e) => write!(f, "the node cannot start its networks: {e}"),
        }
    }
}

impl std::error::Error for Stop {}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A started node, before its engine.
pub struct Running<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    pub store: StoreTask<E, T, S>,
    pub chain_id: ChainId,
    /// K1's key, for a voter.
    pub key: Option<Box<CompositeSigningKey>>,
    /// K3's cell: the engine raises it from the vote sender and the reporter.
    pub cell: EpochCell,
    /// The synced entry's finalization (storage Y5), for AP6's [`floor`] and marshal's start.
    pub synced: Option<Finalized>,
    store_stopped: oneshot::Receiver<Fatal>,
    record: Option<Handle<Stop>>,
}

impl<E, T, S> Running<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Resolves when the node must stop: the store or the signer record failed.
    pub async fn stopped(self) -> Stop {
        let store = async {
            Stop::Fatal(
                self.store_stopped
                    .await
                    .unwrap_or_else(|_| Fatal("the store's writer is gone".into())),
            )
        };
        let record = async {
            match self.record {
                Some(task) => task
                    .await
                    .unwrap_or_else(|e| Stop::Corrupt(format!("the record's task ended: {e}"))),
                None => future::pending().await,
            }
        };
        match future::select(pin!(store), pin!(record)).await {
            Either::Left((stop, _)) | Either::Right((stop, _)) => stop,
        }
    }
}

/// Starts the node from its provisioned stores (D2): steps 1–6 above. `context` is the node's
/// root context: the writer, the record's task and the retention task are its children, and CW
/// aborts a task's children when it ends.
pub async fn start<E, T, S>(context: E, config: Config<T, S>) -> Result<Running<E, T, S>, Stop>
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock + Metrics + CryptoRng,
    T: OrderedTranslator,
    S: Strategy,
{
    // A voter's record is found first: a missing one stops the node before G4 touches the
    // stores (its open lists both copies before CW opens them). K1 runs only after the chain
    // check below, so a wrong genesis never retires the key.
    let record = if config.votes {
        Some(
            Record::open(context.child("signer"))
                .await
                .map_err(Stop::Signer)?,
        )
    } else {
        None
    };

    // 1. G4. Open never creates: a missing store is an error, not a fresh start. A syncing
    // start first takes a peer's state at X through the handover (D-5).
    let expected = chain_id(&config.genesis);
    let store = match &config.begin {
        Begin::Genesis => Store::open(context.child("store"), &config.layout)
            .await
            .map_err(Stop::Store)?,
        Begin::Sync(fetch) => {
            let context = context.child("join");
            join(context, &config.layout, &expected, &config.genesis, fetch).await?
        }
    };

    // 2. D2: the committed tip's header names the configured genesis's chain.
    check_chain(&store, expected).await?;
    let chain = Chain::of(&config.genesis).map_err(|e| Stop::Genesis(format!("{e:?}")))?;
    let first_member = first_member(&config.genesis)?;

    // 3. K1, for a voter only: a node that does not vote has no record.
    let (record, key) = match record {
        Some(mut record) => match record.start(expected.0, 0).await.map_err(Stop::Signer)? {
            Startup::Vote(key) => (Some(record), Some(key)),
            Startup::Unbound => return Err(Stop::Unbound),
            Startup::Retired(reason) => return Err(Stop::Retired(reason)),
        },
        None => (None, None),
    };

    // 4. AP6's input from the store: the synced entry's finalization, while the WAL holds it.
    let synced = store.synced_finalization().map(decode_synced).transpose()?;

    let (store, store_stopped) = StoreTask::new(
        context.child("writer"),
        store,
        chain,
        first_member,
        config.charge,
    );

    // 5. K3's write, off the voting path.
    let cell = EpochCell::default();
    let record = record.map(|record| {
        let cell = cell.clone();
        context
            .child("record")
            .spawn(move |_| record_votes(record, cell))
    });

    // 6. R3's pruning, with RT0's hour kept.
    let retained = store.clone();
    context
        .child("retention")
        .spawn(move |context| retain(context, retained));

    Ok(Running {
        store,
        chain_id: expected,
        key,
        cell,
        synced,
        store_stopped,
        record,
    })
}

/// D2: the chain ID in the committed tip's header, which the archive keeps (R3), is the
/// genesis body's hash. Every header carries it, genesis's included.
async fn check_chain<E, T, S>(store: &Store<E, T, S>, expected: ChainId) -> Result<(), Stop>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    let tip = store.published().tip().header.height;
    let retained = store
        .retained(tip)
        .await
        .map_err(Stop::Store)?
        .ok_or_else(|| Stop::Corrupt(format!("the committed block {tip} is not retained")))?;
    let header = HeaderM1::decode(&retained.header)
        .map_err(|e| Stop::Corrupt(format!("the committed header {tip}: {e:?}")))?;
    if header.chain_id != expected {
        return Err(Stop::OtherChain {
            stored: header.chain_id,
            expected,
        });
    }
    Ok(())
}

/// The committee's first member, which genesis's context names (block codec).
fn first_member(genesis: &[u8]) -> Result<kestrel_consensus::key::ValidatorKey, Stop> {
    let invalid = |e: &dyn fmt::Debug| Stop::Genesis(format!("{e:?}"));
    let genesis = Genesis::decode(genesis).map_err(|e| invalid(&e))?;
    let admitted = kestrel_execution::genesis::admit(&genesis).map_err(|e| invalid(&e))?;
    admitted
        .committee()
        .members()
        .first()
        .map(|m| m.key.clone())
        .ok_or_else(|| Stop::Genesis("the committee is empty".into()))
}

/// K3's task: writes BINDING for each epoch the cell rises to. `record_vote` writes only when
/// the epoch is newer than BINDING's. A failed write stops the node.
async fn record_votes<E>(mut record: Record<E>, cell: EpochCell) -> Stop
where
    E: commonware_storage::Context + Supervisor,
{
    let mut epochs = cell.subscribe();
    loop {
        let epoch = *epochs.borrow_and_update();
        if let Some(epoch) = epoch
            && let Err(e) = record.record_vote(epoch).await
        {
            return Stop::Signer(e);
        }
        // `cell` holds the sender, so this waits for the next raise.
        if epochs.changed().await.is_err() {
            return Stop::Corrupt("K3's cell closed".into());
        }
    }
}

/// R3's retention task: every `PRUNE_EVERY`, prunes to RT0's hour below the committed tip. A
/// raised b is the R3 alarm: an error-level log and a count. A store error ends the task; the
/// store's own stop signal reports it.
async fn retain<E, T, S>(context: E, store: StoreTask<E, T, S>)
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock,
    T: OrderedTranslator,
    S: Strategy,
{
    let capped: Counter = context.counter(
        "retention_capped",
        "prunes whose retention window exceeded SPAN_MAX heights (R3)",
    );
    loop {
        context.sleep(PRUNE_EVERY).await;
        let b = store.committed().saturating_sub(RT0_HEIGHTS);
        match store.prune(b).await {
            Ok(retention) if retention.capped => {
                tracing::error!(
                    asked = b,
                    kept_from = retention.b,
                    "R3 alarm: the retention window exceeds SPAN_MAX heights"
                );
                capped.inc();
            }
            Ok(_) => {}
            Err(_) => return,
        }
    }
}

/// AP6: Simplex starts from the newer of marshal's newest finalization and the synced entry's,
/// or from genesis (`None`) with neither.
pub fn floor(marshal: Option<Finalized>, synced: Option<Finalized>) -> Option<Finalized> {
    match (marshal, synced) {
        (Some(m), Some(s)) => Some(if s.round() > m.round() { s } else { m }),
        (m, s) => m.or(s),
    }
}

/// The synced entry's finalization (storage Y5), as the store kept it. The store checked that
/// it names X's block when it was written; failing to decode now is corruption.
pub fn decode_synced(bytes: &[u8]) -> Result<Finalized, Stop> {
    if bytes.len() > FINALIZATION_MAX {
        return Err(Stop::Corrupt(format!(
            "the synced finalization is {} bytes",
            bytes.len()
        )));
    }
    Finalized::decode_cfg(Copying(bytes), &MAX_ADMITTED)
        .map_err(|e| Stop::Corrupt(format!("the synced finalization: {e}")))
}

#[cfg(test)]
#[path = "start_tests.rs"]
pub(crate) mod tests;
