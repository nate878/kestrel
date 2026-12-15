//! The store's writer (execution AP3; PR 6 requirement 2). Every write to the `Store`
//! (certification, the leader's build, delivery and pruning) runs one at a time, in arrival
//! order, and never reads a clock.
//!
//! A request first awaits the store slot's write lock. CW's `AsyncRwLock` is tokio's, which
//! grants it first in, first out. Once it holds the lock, the request spawns its work as a task
//! of the handle's own context, the node's, never the caller's: CW aborts a task's children when
//! the task ends, so a caller that is dropped or aborted can never stop work in flight. A caller
//! dropped while still waiting for the lock has started nothing. Readers (admission, proof jobs)
//! borrow the store under the read lock between requests.
//!
//! A store error is corruption or a storage fault: the slot is left empty, the stop signal fires
//! once, and the node stops. Every later request finds the slot empty and is `Fatal` at once.

use crate::block::Block;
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
}

/// The leader's build (BP2, D-3 of decision 0038): the block, certified by this store.
#[derive(Debug)]
pub enum Built {
    Block(Box<Block>),
    Refused(Reject),
    Missing { from: u64 },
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

/// Simulated time charged for one request's store work (decision 0041, D-2; decision 0048).
/// Absent from release builds.
#[cfg(any(test, feature = "test-utils"))]
pub type Charge =
    Arc<dyn Fn(Work) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// One request's store work, as the store counts it: the blocks its ledger executed, and the
/// height it committed, if it committed a new block (cached or executed).
#[cfg(any(test, feature = "test-utils"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Work {
    pub executed: u64,
    pub committed: Option<u64>,
}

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
        };
        (task, stopped)
    }

    async fn ask<V>(&self, make: impl FnOnce(oneshot::Sender<V>) -> Request) -> Result<V, Fatal> {
        // Cancelled while waiting, the caller has started nothing.
        let mut guard = self.shared.clone().write_owned().await;
        let Some(store) = guard.take() else {
            return Err(stopped());
        };
        let (reply, answer) = oneshot::channel();
        let request = make(reply);
        let (worker, stop) = (self.worker.clone(), self.stop.clone());
        // No await between taking the lock and spawning: the work is the node's from here.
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
            });
        answer.await.map_err(|_| stopped())
    }

    /// G1 for `block`, with `ancestry` (oldest first) from the committed block up to its parent
    /// when the parent's state is not held.
    pub async fn certify(&self, block: &Block, ancestry: &[Block]) -> Result<Verdict, Fatal> {
        self.ask(|reply| Request::Certify {
            block: block.clone(),
            ancestry: ancestry.to_vec(),
            reply,
        })
        .await
    }

    /// The leader's block on `parent` (BP2), certified before it is returned.
    pub async fn build(
        &self,
        parent: Digest,
        context: Vec<u8>,
        timestamp_ms: u64,
        pool: Vec<Arc<Transaction>>,
    ) -> Result<Built, Fatal> {
        self.ask(|reply| Request::Build {
            parent,
            context,
            timestamp_ms,
            pool,
            reply,
        })
        .await
    }

    /// G5 for a finalized block. `Err(Reject)` is a gap refused from the header alone.
    pub async fn deliver(&self, block: &Block) -> Result<Result<(), Reject>, Fatal> {
        self.ask(|reply| Request::Deliver {
            block: block.clone(),
            reply,
        })
        .await
    }

    /// R3's pruning to `b`, with V2's window kept.
    pub async fn prune(&self, b: u64) -> Result<Retention, Fatal> {
        self.ask(|reply| Request::Prune { b, reply }).await
    }

    /// Whether the store holds the executed state of block `digest` at `height`
    /// (`Store::holds`), read under the lock: the ancestry walk reads only past it (AP5).
    pub async fn holds(&self, height: u64, digest: &Digest) -> Result<bool, Fatal> {
        let slot = self.shared.read().await;
        slot.as_ref()
            .map(|s| s.holds(height, digest))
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
                self.charge(&store, before, None).await;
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
                self.charge(&store, before, None).await;
                let _ = reply.send(built);
                store
            }
            Request::Deliver { block, reply } => {
                #[cfg(any(test, feature = "test-utils"))]
                let tip = store.published().tip().header.height;
                let (store, delivered) = store.deliver(&self.chain, block.bytes()).await?;
                #[cfg(any(test, feature = "test-utils"))]
                {
                    let now = store.published().tip().header.height;
                    self.charge(&store, before, (now > tip).then_some(now))
                        .await;
                }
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

    /// Charges this request's work: the blocks the store executed (its own count, D-2) and a
    /// new commit. Nothing is charged for a request that did neither.
    #[cfg(any(test, feature = "test-utils"))]
    async fn charge<E, T, S>(&self, store: &Store<E, T, S>, before: u64, committed: Option<u64>)
    where
        E: commonware_storage::Context + Spawner,
        T: OrderedTranslator,
        S: Strategy,
    {
        let executed = store.executions().saturating_sub(before);
        if let Some(charge) = &self.charge
            && (executed > 0 || committed.is_some())
        {
            charge(Work {
                executed,
                committed,
            })
            .await;
        }
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
pub(crate) mod tests;
