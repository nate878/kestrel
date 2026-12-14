//! The store's writer (execution AP3; PR 6 requirement 2). Every write to the `Store`
//! (certification, the leader's build, delivery and pruning) runs one at a time, in arrival
//! order, and never reads a clock.
//!
//! A certification or build first takes the writer's slot (`gate`, execution AP7), newest view
//! first; deliveries and pruning do not. Every request then awaits the store slot's write lock.
//! CW's `AsyncRwLock` is tokio's, which grants it first in, first out. The slot moves into the
//! request's task and is freed when its work ends, never when its caller drops. Once it holds the lock, the request spawns its work as a task
//! of the handle's own context, the node's, never the caller's: CW aborts a task's children when
//! the task ends, so a caller that is dropped or aborted can never stop work in flight. A caller
//! dropped while still waiting for the lock has started nothing. Readers (admission, proof jobs)
//! borrow the store under the read lock between requests.
//!
//! A store error is corruption or a storage fault: the slot is left empty, the stop signal fires
//! once, and the node stops. Every later request finds the slot empty and is `Fatal` at once.

use crate::block::Block;
use crate::gate::{Gate, Permit};
use crate::proofs::Shared;
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::{Spawner, Supervisor};
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::channel::oneshot;
use commonware_utils::sync::{AsyncRwLock, Mutex};
use core::fmt;
use kestrel_consensus::key::ValidatorKey;
use kestrel_execution::ledger::validity::Chain;
use kestrel_execution::store::{Error, Kept, Published, Reject, Retention, Store};
use kestrel_protocol::tx::Transaction;
use std::sync::Arc;

/// A certification's answer (storage G1).
#[derive(Debug)]
pub enum Verdict {
    Certified,
    /// The block is invalid; nothing was written.
    Refused(Reject),
    /// The parent's state is not held: certify again with the ancestry from height `from` up
    /// (execution AP5).
    Missing {
        from: u64,
    },
    /// The view is at or below the finalized view: nothing ran (AP7).
    Stale,
}

/// The leader's build (BP2, D-3 of decision 0038): the block, certified by this store.
#[derive(Debug)]
pub enum Built {
    Block(Box<Block>),
    Refused(Reject),
    Missing {
        from: u64,
    },
    /// The view is at or below the finalized view: nothing ran (AP7).
    Stale,
}

/// The store stopped: a storage fault or corruption. The node stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fatal(pub String);

impl fmt::Display for Fatal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the store stopped the node: {}", self.0)
    }
}

impl std::error::Error for Fatal {}

fn stopped() -> Fatal {
    Fatal("the store has stopped".into())
}

/// Simulated time charged for the blocks one request executed (decision 0041, D-2). The sim's
/// only addition to the node; absent from release builds.
#[cfg(any(test, feature = "test-utils"))]
pub type Charge =
    Arc<dyn Fn(u64) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// The sim's charge, or nothing in a release build.
#[cfg(any(test, feature = "test-utils"))]
pub type MaybeCharge = Option<Charge>;
#[cfg(not(any(test, feature = "test-utils")))]
pub type MaybeCharge = Option<()>;

enum Request {
    Certify {
        block: Block,
        ancestry: Vec<Block>,
        reply: oneshot::Sender<Verdict>,
    },
    Build {
        parent: Digest,
        context: Vec<u8>,
        timestamp_ms: u64,
        pool: Vec<Arc<Transaction>>,
        reply: oneshot::Sender<Built>,
    },
    Deliver {
        block: Block,
        reply: oneshot::Sender<Result<(), Reject>>,
    },
    Prune {
        b: u64,
        reply: oneshot::Sender<Retention>,
    },
}

/// A handle on the store's writer.
pub struct StoreTask<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    /// The node's context: each request's work is its child, never the caller's.
    context: Arc<E>,
    shared: Shared<E, T, S>,
    published: Published,
    worker: Arc<Worker>,
    stop: Arc<Mutex<Option<oneshot::Sender<Fatal>>>>,
    /// The slot for certifications and builds (AP7).
    gate: Gate,
}

impl<E, T, S> Clone for StoreTask<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    fn clone(&self) -> Self {
        Self {
            context: self.context.clone(),
            shared: self.shared.clone(),
            published: self.published.clone(),
            worker: self.worker.clone(),
            stop: self.stop.clone(),
            gate: self.gate.clone(),
        }
    }
}

impl<E, T, S> StoreTask<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    /// The writer for `store`, opened (G4), under the chain's rules and the committee's first
    /// member (genesis's context). `context` must live as long as the node: the node's root
    /// context. The receiver resolves once, with the first store error, which stops the node.
    pub fn new(
        context: E,
        store: Store<E, T, S>,
        chain: Chain,
        first_member: ValidatorKey,
        charge: MaybeCharge,
    ) -> (Self, oneshot::Receiver<Fatal>) {
        #[cfg(not(any(test, feature = "test-utils")))]
        let _ = charge;
        let (stop, stopped) = oneshot::channel();
        let task = Self {
            context: Arc::new(context),
            published: store.published(),
            shared: Arc::new(AsyncRwLock::new(Some(store))),
            worker: Arc::new(Worker {
                chain,
                first_member,
                #[cfg(any(test, feature = "test-utils"))]
                charge,
            }),
            stop: Arc::new(Mutex::new(Some(stop))),
            gate: Gate::default(),
        };
        (task, stopped)
    }

    /// The writer with `slots` slots, to measure the choice (decision 0042).
    #[cfg(test)]
    pub(crate) fn with_slots(mut self, slots: usize) -> Self {
        self.gate = Gate::with_slots(slots);
        self
    }

    /// Marshal finalized `view`: certifications and builds at or below it never run (AP7).
    pub fn finalized(&self, view: u64) {
        self.gate.finalized(view);
    }

    /// Whether the store holds `digest`'s executed state (`Store::holds`), read under the lock.
    pub async fn holds(&self, digest: &Digest) -> Result<bool, Fatal> {
        let slot = self.shared.read().await;
        slot.as_ref().map(|s| s.holds(digest)).ok_or_else(stopped)
    }

    /// Serves one request. With a `view`, it takes the slot first, and is `Ok(None)` when the
    /// view is at or below the finalized view, on arrival, while waiting or at its start.
    async fn ask<V>(
        &self,
        view: Option<u64>,
        make: impl FnOnce(oneshot::Sender<V>) -> Request,
    ) -> Result<Option<V>, Fatal> {
        // Cancelled while waiting for the slot or the lock, the caller has started nothing.
        let permit: Option<Permit> = match view {
            Some(view) => match self.gate.acquire(view).await {
                Some(permit) => Some(permit),
                None => return Ok(None),
            },
            None => None,
        };
        let mut guard = self.shared.clone().write_owned().await;
        if view.is_some_and(|v| self.gate.is_finalized(v)) {
            return Ok(None);
        }
        let Some(store) = guard.take() else {
            return Err(stopped());
        };
        let (reply, answer) = oneshot::channel();
        let request = make(reply);
        let (worker, stop) = (self.worker.clone(), self.stop.clone());
        // No await between taking the lock and spawning: the work is the node's from here, and
        // so is the slot, freed only after the work and the lock.
        self.context
            .child("store_request")
            .spawn(move |_| async move {
                match worker.serve(store, request).await {
                    Ok(store) => *guard = Some(store),
                    // The slot stays empty; the request's reply was dropped with it.
                    Err(e) => {
                        if let Some(stop) = stop.lock().take() {
                            let _ = stop.send(Fatal(e.to_string()));
                        }
                    }
                }
                drop(guard);
                drop(permit);
            });
        answer.await.map(Some).map_err(|_| stopped())
    }

    /// G1 for `block` in round `view`, with `ancestry` (oldest first) from the committed block up
    /// to its parent when the parent's state is not held.
    pub async fn certify(
        &self,
        block: &Block,
        ancestry: &[Block],
        view: u64,
    ) -> Result<Verdict, Fatal> {
        let verdict = self
            .ask(Some(view), |reply| Request::Certify {
                block: block.clone(),
                ancestry: ancestry.to_vec(),
                reply,
            })
            .await?;
        Ok(verdict.unwrap_or(Verdict::Stale))
    }

    /// The leader's block on `parent` (BP2) in round `view`, certified before it is returned.
    pub async fn build(
        &self,
        parent: Digest,
        context: Vec<u8>,
        timestamp_ms: u64,
        pool: Vec<Arc<Transaction>>,
        view: u64,
    ) -> Result<Built, Fatal> {
        let built = self
            .ask(Some(view), |reply| Request::Build {
                parent,
                context,
                timestamp_ms,
                pool,
                reply,
            })
            .await?;
        Ok(built.unwrap_or(Built::Stale))
    }

    /// G5 for a finalized block, in arrival order. `Err(Reject)` is a gap refused from the
    /// header alone.
    pub async fn deliver(&self, block: &Block) -> Result<Result<(), Reject>, Fatal> {
        self.ask(None, |reply| Request::Deliver {
            block: block.clone(),
            reply,
        })
        .await?
        .ok_or_else(stopped)
    }

    /// R3's pruning to `b`, with V2's window kept, in arrival order.
    pub async fn prune(&self, b: u64) -> Result<Retention, Fatal> {
        self.ask(None, |reply| Request::Prune { b, reply })
            .await?
            .ok_or_else(stopped)
    }

    /// The store, for readers: borrow it under the read lock, never across a request. The slot
    /// is empty once the store has stopped.
    pub fn shared(&self) -> Shared<E, T, S> {
        self.shared.clone()
    }

    pub fn published(&self) -> Published {
        self.published.clone()
    }

    /// The committed height (G3's published tip).
    pub fn committed(&self) -> u64 {
        self.published.tip().header.height
    }

    /// The committee's first member, which genesis's context names (block codec).
    pub fn first_member(&self) -> &ValidatorKey {
        &self.worker.first_member
    }
}

struct Worker {
    chain: Chain,
    first_member: ValidatorKey,
    #[cfg(any(test, feature = "test-utils"))]
    charge: Option<Charge>,
}

impl Worker {
    /// Serves one request on `store`. A reply whose caller is gone is dropped; the work is done.
    async fn serve<E, T, S>(
        &self,
        store: Store<E, T, S>,
        request: Request,
    ) -> Result<Store<E, T, S>, Error>
    where
        E: commonware_storage::Context + Spawner,
        T: OrderedTranslator,
        S: Strategy,
    {
        #[cfg(any(test, feature = "test-utils"))]
        let before = store.executions();
        let store = match request {
            Request::Certify {
                block,
                ancestry,
                reply,
            } => {
                let above: Vec<Vec<u8>> = ancestry.iter().map(|b| b.bytes().to_vec()).collect();
                let (store, verdict) = store.certify(&self.chain, block.bytes(), &above).await?;
                let verdict = match verdict {
                    Ok(_) => Verdict::Certified,
                    Err(Reject::MissingAncestry { from }) => Verdict::Missing { from },
                    Err(r) => Verdict::Refused(r),
                };
                #[cfg(any(test, feature = "test-utils"))]
                self.charge(&store, before).await;
                let _ = reply.send(verdict);
                store
            }
            Request::Build {
                parent,
                context,
                timestamp_ms,
                pool,
                reply,
            } => {
                let txs = pool.iter().map(|t| t.as_ref());
                let (store, built) = store
                    .build(&self.chain, &parent, &context, timestamp_ms, txs)
                    .await?;
                let built = match built {
                    Ok(bytes) => match Block::new(bytes.into(), &self.first_member) {
                        Ok(block) => Built::Block(Box::new(block)),
                        Err(e) => return Err(Error::Corrupt(format!("built block: {e:?}"))),
                    },
                    Err(Reject::MissingAncestry { from }) => Built::Missing { from },
                    Err(r) => Built::Refused(r),
                };
                #[cfg(any(test, feature = "test-utils"))]
                self.charge(&store, before).await;
                let _ = reply.send(built);
                store
            }
            Request::Deliver { block, reply } => {
                let (store, delivered) = store.deliver(&self.chain, block.bytes()).await?;
                #[cfg(any(test, feature = "test-utils"))]
                self.charge(&store, before).await;
                let _ = reply.send(delivered);
                store
            }
            Request::Prune { b, reply } => {
                let (store, retention) = store.prune_retained(b, Kept::V2).await?;
                let _ = reply.send(retention);
                store
            }
        };
        Ok(store)
    }

    /// Charges the blocks the store executed for this request (its own count, D-2).
    #[cfg(any(test, feature = "test-utils"))]
    async fn charge<E, T, S>(&self, store: &Store<E, T, S>, before: u64)
    where
        E: commonware_storage::Context + Spawner,
        T: OrderedTranslator,
        S: Strategy,
    {
        let executed = store.executions().saturating_sub(before);
        if let Some(charge) = &self.charge
            && executed > 0
        {
            charge(executed).await;
        }
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
