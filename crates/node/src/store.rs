//! The store task (execution AP3; PR 6 requirement 2). One long-lived task, started with the
//! node, owns every write to the `Store`: certification, the leader's build, delivery and
//! pruning, served one at a time in arrival order. It never reads a clock. A caller sends a
//! request and awaits the reply; dropping the caller never cancels the work, because the work
//! runs on this task, not the caller's. Readers (admission, proof jobs) borrow the store under
//! the shared slot's read lock between requests.
//!
//! A store error is corruption or a storage fault: the task stops, leaves the slot empty, and
//! its handle resolves with the error, which stops the node. Every later request is `Fatal`.

use crate::block::Block;
use crate::proofs::Shared;
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::{Handle, Spawner};
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::channel::{mpsc, oneshot};
use commonware_utils::sync::AsyncRwLock;
use core::fmt;
use kestrel_execution::ledger::validity::Chain;
use kestrel_execution::store::{Error, Kept, Published, Reject, Retention, Store};
use kestrel_protocol::tx::Transaction;
use std::sync::Arc;

/// Requests waiting for the task. Callers are consensus's verifications and proposals, which CW
/// bounds, marshal's deliveries (`max_pending_acks`) and the pruner. A caller reserves its place
/// before it builds its request, and one that is cancelled while waiting takes none.
pub const QUEUE: usize = 64;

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

/// Simulated time charged for the blocks one request executed (decision 0041, D-2). The sim's
/// only addition to the node; absent from release builds.
#[cfg(feature = "test-utils")]
pub type Charge =
    Arc<dyn Fn(usize) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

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

/// A handle on the store task.
pub struct StoreTask<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    requests: mpsc::Sender<Request>,
    shared: Shared<E, T, S>,
    published: Published,
    first_member: kestrel_consensus::key::ValidatorKey,
}

impl<E, T, S> Clone for StoreTask<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    fn clone(&self) -> Self {
        Self {
            requests: self.requests.clone(),
            shared: self.shared.clone(),
            published: self.published.clone(),
            first_member: self.first_member.clone(),
        }
    }
}

fn stopped<V>(_: V) -> Fatal {
    Fatal("the store task has stopped".into())
}

impl<E, T, S> StoreTask<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Starts the task under `context`, the node's own, with `store` opened (G4), the chain's
    /// rules and the committee's first member (genesis's context). The handle resolves only
    /// when the store fails.
    pub fn spawn(
        context: E,
        store: Store<E, T, S>,
        chain: Chain,
        first_member: kestrel_consensus::key::ValidatorKey,
        #[cfg(feature = "test-utils")] charge: Option<Charge>,
        #[cfg(not(feature = "test-utils"))] _charge: Option<()>,
    ) -> (Self, Handle<Result<(), Fatal>>) {
        let published = store.published();
        let shared: Shared<E, T, S> = Arc::new(AsyncRwLock::new(Some(store)));
        let (requests, mut rx) = mpsc::channel::<Request>(QUEUE);
        let slot = shared.clone();
        let first = first_member.clone();
        let handle = context.spawn(move |_| async move {
            let worker = Worker {
                chain,
                first_member: first,
                #[cfg(feature = "test-utils")]
                charge,
            };
            while let Some(request) = rx.recv().await {
                let mut guard = slot.write().await;
                let Some(store) = guard.take() else {
                    return Err(Fatal("the store is gone".into()));
                };
                let store = worker
                    .serve(store, request)
                    .await
                    .map_err(|e| Fatal(format!("{e:?}")))?;
                *guard = Some(store);
            }
            Ok(())
        });
        (
            Self {
                requests,
                shared,
                published,
                first_member,
            },
            handle,
        )
    }

    async fn ask<V>(&self, make: impl FnOnce(oneshot::Sender<V>) -> Request) -> Result<V, Fatal> {
        let place = self.requests.reserve().await.map_err(stopped)?;
        let (reply, answer) = oneshot::channel();
        place.send(make(reply));
        answer.await.map_err(stopped)
    }

    /// G1 for `block`, with `ancestry` (oldest first) from the committed block up to its parent
    /// when the parent's state is not held.
    pub async fn certify(&self, block: &Block, ancestry: &[Block]) -> Result<Verdict, Fatal> {
        let (block, ancestry) = (block.clone(), ancestry.to_vec());
        self.ask(|reply| Request::Certify {
            block,
            ancestry,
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
        let block = block.clone();
        self.ask(|reply| Request::Deliver { block, reply }).await
    }

    /// R3's pruning to `b`, with V2's window kept.
    pub async fn prune(&self, b: u64) -> Result<Retention, Fatal> {
        self.ask(|reply| Request::Prune { b, reply }).await
    }

    /// The store, for readers: borrow it under the read lock, never across a request.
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

    /// Requests waiting for the task, for tests.
    #[cfg(test)]
    pub(crate) fn queued(&self) -> usize {
        self.requests.max_capacity() - self.requests.capacity()
    }

    /// The committee's first member, which genesis's context names (block codec).
    pub fn first_member(&self) -> &kestrel_consensus::key::ValidatorKey {
        &self.first_member
    }
}

struct Worker {
    chain: Chain,
    first_member: kestrel_consensus::key::ValidatorKey,
    #[cfg(feature = "test-utils")]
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
        match request {
            Request::Certify {
                block,
                ancestry,
                reply,
            } => {
                #[cfg(feature = "test-utils")]
                let executed = charged::executed(&store, &ancestry, &block).await?;
                let above: Vec<Vec<u8>> = ancestry.iter().map(|b| b.bytes().to_vec()).collect();
                let (store, verdict) = store.certify(&self.chain, block.bytes(), &above).await?;
                let verdict = match verdict {
                    Ok(_) => Verdict::Certified,
                    Err(Reject::MissingAncestry { from }) => Verdict::Missing { from },
                    Err(r) => Verdict::Refused(r),
                };
                // Nothing is executed for a missing parent, a foreign branch or a wrong height
                // (G1 refuses them first), as the sim charged before (`coded/certify.rs`).
                #[cfg(feature = "test-utils")]
                self.charge(match verdict {
                    Verdict::Missing { .. }
                    | Verdict::Refused(Reject::ForeignBranch | Reject::Height) => 0,
                    _ => executed,
                })
                .await;
                let _ = reply.send(verdict);
                Ok(store)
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
                    Ok(bytes) => {
                        // The builder executes the block, then certifies it (decision 0038,
                        // D-3). A rebuild of bytes already held certifies from the cache and
                        // is charged the same: the sim's charge is an upper bound there.
                        #[cfg(feature = "test-utils")]
                        self.charge(2).await;
                        match Block::new(bytes.into(), &self.first_member) {
                            Ok(block) => Built::Block(Box::new(block)),
                            Err(e) => return Err(Error::Corrupt(format!("built block: {e:?}"))),
                        }
                    }
                    Err(Reject::MissingAncestry { from }) => Built::Missing { from },
                    Err(r) => Built::Refused(r),
                };
                let _ = reply.send(built);
                Ok(store)
            }
            Request::Deliver { block, reply } => {
                #[cfg(feature = "test-utils")]
                let executed = charged::executed(&store, &[], &block).await?;
                let (store, delivered) = store.deliver(&self.chain, block.bytes()).await?;
                // A gap is refused from the header alone, before anything executes.
                #[cfg(feature = "test-utils")]
                self.charge(if delivered.is_ok() { executed } else { 0 })
                    .await;
                let _ = reply.send(delivered);
                Ok(store)
            }
            Request::Prune { b, reply } => {
                let (store, retention) = store.prune_retained(b, Kept::V2).await?;
                let _ = reply.send(retention);
                Ok(store)
            }
        }
    }

    #[cfg(feature = "test-utils")]
    async fn charge(&self, executed: usize) {
        if let Some(charge) = &self.charge
            && executed > 0
        {
            charge(executed).await;
        }
    }
}

/// How many blocks a request executes, for the sim's charge: those above the committed block
/// from the newest one the store does not hold.
#[cfg(feature = "test-utils")]
mod charged {
    use super::*;
    use kestrel_execution::state::Changes;

    pub(super) async fn executed<E, T, S>(
        store: &Store<E, T, S>,
        ancestry: &[Block],
        block: &Block,
    ) -> Result<usize, Error>
    where
        E: commonware_storage::Context + Spawner,
        T: OrderedTranslator,
        S: Strategy,
    {
        let committed = store.published().tip().header.height;
        let path: Vec<&Block> = ancestry
            .iter()
            .chain(std::iter::once(block))
            .filter(|b| b.header().height > committed)
            .collect();
        for (i, b) in path.iter().enumerate().rev() {
            let held = store
                .propose(&b.header().digest(), &Changes::new(), &[])
                .await?
                .is_ok();
            if held {
                return Ok(path.len() - 1 - i);
            }
        }
        Ok(path.len())
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
