//! The application CW's coded `Marshaled` wraps (execution AP1–AP5). Marshal owns blocks and
//! their durability; the store owns execution and state (decision 0034). Every store call goes
//! to the store task (AP3), so a proposal or verification that consensus drops never cancels
//! store work (PR 6 requirement 2).
//!
//! - `propose` (AP1, BP1, BP2): waits for BP1's time, builds from T5's pool on the parent CW
//!   names, and returns only a block its own store certified (requirement 3).
//! - `verify` (AP2, BV2): true once the store certifies the block under the context CW passes;
//!   false only for a permanently invalid block; otherwise pending.
//! - Both read marshal's ancestry only as deep as the store lacks state (AP5; requirement 1),
//!   and wait while AP4's pause holds or the committed block is more than 64 heights below
//!   marshal's finalized one (AP5).
//! - Delivery (AP3): each finalized block marshal reports goes to `Store::deliver`, then its
//!   acknowledgement, then admission's `committed` (T5; requirement 7).

use crate::block::{Block, Ctx};
use crate::clock::Pause;
use crate::pool::Admission;
use crate::propose::timestamp;
use crate::store::{Built, Fatal, StoreTask, Verdict};
use commonware_actor::Feedback;
use commonware_codec::Encode as _;
use commonware_consensus::marshal::Update;
use commonware_consensus::marshal::ancestry::Ancestry;
use commonware_consensus::{Application, Heightable as _, Reporter};
use commonware_cryptography::{Digested, Digestible as _};
use commonware_parallel::Strategy;
use commonware_runtime::{Clock, Spawner, Supervisor};
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::Acknowledgement as _;
use commonware_utils::acknowledgement::Exact;
use commonware_utils::sync::AsyncMutex;
use core::time::Duration;
use futures::StreamExt as _;
use futures::channel::mpsc;
use futures::future::Either;
use kestrel_consensus::scheme::Scheme;
use kestrel_protocol::block::Block as Raw;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

/// AP5: how far the committed block may trail marshal's finalized one before the node stops
/// proposing and verifying, and catches up through delivery.
pub const CATCH_UP_GAP: u64 = 64;
/// BV2: how far ahead of the clock a block's time may be, in ms.
pub const AHEAD_MS: u64 = 1_000;
/// BV2: how far behind the clock a block's time may be, in ms.
pub const BEHIND_MS: u64 = 10_000;
/// How often a waiting `verify` looks again at the pause and the gap.
const RECHECK: Duration = Duration::from_millis(50);

/// The node's admission, shared with the transaction channel (PR 7).
pub type Shared<C, P> = Arc<AsyncMutex<Admission<C, P>>>;

/// A finalized block and marshal's acknowledgement, in delivery order.
type Delivery = (Digested<Block>, Exact);

pub struct App<E, T, S, C, P>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    C: Clock + Supervisor,
    P: Ord + Clone,
{
    store: StoreTask<E, T, S>,
    admission: Shared<C, P>,
    clock: Arc<C>,
    pause: Pause,
    finalized: Arc<AtomicU64>,
    deliveries: mpsc::UnboundedSender<Delivery>,
}

impl<E, T, S, C, P> Clone for App<E, T, S, C, P>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    C: Clock + Supervisor,
    P: Ord + Clone,
{
    fn clone(&self) -> Self {
        Self {
            store: self.store.clone(),
            admission: self.admission.clone(),
            clock: self.clock.clone(),
            pause: self.pause.clone(),
            finalized: self.finalized.clone(),
            deliveries: self.deliveries.clone(),
        }
    }
}

impl<E, T, S, C, P> App<E, T, S, C, P>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    C: Clock + Supervisor + Spawner + Send + Sync + 'static,
    P: Ord + Clone + Send + Sync + 'static,
{
    /// The application, with its delivery task started under `context`, the node's own. `clock`
    /// times BP1, BV2 and the waits; `pause` is AP4's watcher. The delivery task's handle
    /// resolves only with the `Fatal` that stops the node.
    pub fn new(
        context: C,
        store: StoreTask<E, T, S>,
        admission: Shared<C, P>,
        pause: Pause,
    ) -> (Self, commonware_runtime::Handle<Result<(), Fatal>>) {
        // Marshal holds at most `max_pending_acks` deliveries unacknowledged, which bounds this
        // queue (storage G5).
        let (deliveries, rx) = mpsc::unbounded::<Delivery>();
        let handle = context.child("delivery").spawn({
            let (store, admission) = (store.clone(), admission.clone());
            move |_| deliver(store, admission, rx)
        });
        let app = Self {
            store,
            admission,
            clock: Arc::new(context),
            pause,
            finalized: Arc::new(AtomicU64::new(0)),
            deliveries,
        };
        (app, handle)
    }

    /// AP4's pause, or AP5's gap.
    fn blocked(&self) -> bool {
        self.pause.paused()
            || self.finalized.load(Ordering::Acquire)
                > self.store.committed().saturating_add(CATCH_UP_GAP)
    }

    async fn until_unblocked(&self) {
        while self.blocked() {
            self.clock.sleep(RECHECK).await;
        }
    }

    /// BV2: waits until `timestamp_ms` is at most 1 s ahead of the clock. A block more than 10 s
    /// behind never resolves: Commonware's timeout ends the verification.
    async fn in_window(&self, timestamp_ms: u64) {
        loop {
            let now = now_ms(self.clock.as_ref());
            if timestamp_ms > now.saturating_add(AHEAD_MS) {
                let at = UNIX_EPOCH + Duration::from_millis(timestamp_ms - AHEAD_MS);
                self.clock.sleep_until(at).await;
            } else if timestamp_ms.saturating_add(BEHIND_MS) < now {
                futures::future::pending::<()>().await;
            } else {
                return;
            }
        }
    }

    /// Certifies `block` with the ancestry its store lacks (AP5). It reads marshal's ancestry
    /// (newest first, into `read`) only down to the first block whose parent the store holds, or
    /// to just above the committed block, then asks the store. It looks at the store again
    /// before each read and every `RECHECK` (50 ms) while marshal fetches or after its stream
    /// has ended, so a commit or another certification caching the missing state ends the walk
    /// early; a `Missing` on a walk that still looks complete (a held ancestor evicted) reads one
    /// block more. AP4's pause and AP5's gap are checked before every fetch and every store
    /// call. `None` once the store has stopped.
    async fn certify(
        &self,
        block: &Block,
        ancestry: &mut impl Ancestry<Block>,
        read: &mut Vec<Block>,
    ) -> Option<bool> {
        loop {
            // Read down to a held ancestor or the committed block's child, looking at the store
            // again before each read: a commit or another certification can end the walk early.
            while !self.read_enough(block, read).await? {
                if let Some(next) = self.next_or_recheck(ancestry).await {
                    read.push(next);
                }
            }
            self.until_unblocked().await;
            let committed = self.store.committed();
            let above: Vec<Block> = read
                .iter()
                .rev()
                .filter(|b| b.height().get() > committed)
                .cloned()
                .collect();
            match self.store.certify(block, &above).await.ok()? {
                Verdict::Certified => return Some(true),
                Verdict::Refused(_) => return Some(false),
                // A held ancestor was evicted, or the store changed during the call. If the
                // walk still looks complete, the missing block is below it: read one more.
                Verdict::Missing { .. } => {
                    if self.read_enough(block, read).await?
                        && let Some(next) = self.next_or_recheck(ancestry).await
                    {
                        read.push(next);
                    }
                }
            }
        }
    }

    /// Whether the walk has read down to the committed block's child, or to a block whose
    /// parent the store holds (AP5). `None` once the store has stopped.
    async fn read_enough(&self, block: &Block, read: &[Block]) -> Option<bool> {
        let oldest = read.last().unwrap_or(block);
        if oldest.height().get() <= self.store.committed().saturating_add(1) {
            return Some(true);
        }
        let parent = oldest.height().get().saturating_sub(1);
        self.store.holds(parent, &oldest.header().parent).await.ok()
    }

    /// Marshal's next ancestor, or `None` after `RECHECK` so the walk looks at the store again.
    /// The stream's `next` is cancel-safe (its fetch is the stream's), so the race loses
    /// nothing. Polling is bounded: marshal keeps at most 16 verifications alive (consensus E1).
    async fn next_or_recheck(&self, ancestry: &mut impl Ancestry<Block>) -> Option<Block> {
        // A pause or gap may have begun while the walk waited on the store.
        self.until_unblocked().await;
        let next = ancestry.next();
        let tick = self.clock.sleep(RECHECK);
        futures::pin_mut!(next, tick);
        match futures::future::select(next, tick).await {
            Either::Left((Some(next), _)) => Some(next.inner().clone()),
            // Marshal's stream has ended: wait out the tick, then look at the store again.
            Either::Left((None, tick)) => {
                tick.await;
                None
            }
            Either::Right(_) => None,
        }
    }

    /// AP2's verdict on the block at the head of `ancestry`, with BV2's window only for a fresh
    /// proposal (`window`).
    async fn judge(&self, mut ancestry: impl Ancestry<Block>, window: bool) -> bool {
        let Some(block) = ancestry.next().await else {
            return futures::future::pending().await;
        };
        // CW's coded marshal checked the block's context against the one it passes before this
        // call (`marshal/coding/validation.rs`, the proposal's and the reconstruction's context
        // digests), and its parent link and height (`validate_block`).
        let block = block.inner().clone();
        let timestamp_ms = window.then_some(block.header().timestamp_ms);
        if let Some(timestamp_ms) = timestamp_ms {
            self.in_window(timestamp_ms).await;
        }
        self.until_unblocked().await;
        let mut read = Vec::new();
        match self.certify(&block, &mut ancestry, &mut read).await {
            Some(verdict) => {
                self.before_answering(timestamp_ms).await;
                verdict
            }
            None => futures::future::pending().await,
        }
    }

    /// AP4, AP5 and, for a fresh proposal, BV2 again before an answer: the waits may have
    /// outlasted them. A fresh block now too far behind the clock stays pending.
    async fn before_answering(&self, timestamp_ms: Option<u64>) {
        loop {
            self.until_unblocked().await;
            if let Some(timestamp_ms) = timestamp_ms {
                self.in_window(timestamp_ms).await;
            }
            if !self.blocked() {
                return;
            }
        }
    }
}

impl<R, E, T, S, C, P> Application<R> for App<E, T, S, C, P>
where
    R: Send + 'static,
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    C: Clock + Supervisor + Spawner + Send + Sync + 'static,
    P: Ord + Clone + Send + Sync + 'static,
{
    type SigningScheme = Scheme;
    type Context = Ctx;
    type Block = Block;
    type Input = ();

    async fn propose(
        &mut self,
        (_, consensus): (R, Ctx),
        mut ancestry: impl Ancestry<Block>,
        _: (),
    ) -> Option<Digested<Block>> {
        if self.blocked() {
            return None;
        }
        let parent = ancestry.next().await?.inner().clone();
        let at = timestamp(self.clock.as_ref(), parent.header().timestamp_ms).await?;
        if self.blocked() {
            return None;
        }
        let context = consensus.encode().to_vec();
        let pool = self.admission.lock().await.candidates();
        let parent_digest = parent.digest();
        let mut built = self
            .store
            .build(parent_digest, context.clone(), at, pool.clone())
            .await
            .ok()?;
        if let Built::Missing { .. } = built {
            // AP5: execute the parent's path first, then build again, once.
            let mut read = Vec::new();
            if self.certify(&parent, &mut ancestry, &mut read).await != Some(true) {
                return None;
            }
            built = self
                .store
                .build(parent_digest, context, at, pool)
                .await
                .ok()?;
        }
        match built {
            // Rechecked before answering: the waits may have outlasted the pause or the gap.
            Built::Block(block) if !self.blocked() => {
                let digest = block.digest();
                Some(Digested::precomputed(*block, digest))
            }
            _ => None,
        }
    }

    async fn verify(&mut self, _: (R, Ctx), ancestry: impl Ancestry<Block>) -> bool {
        self.judge(ancestry, true).await
    }

    /// Certifying a notarized block (Patch 8): BV2 judges only a fresh proposal.
    async fn verify_notarized(&mut self, _: (R, Ctx), ancestry: impl Ancestry<Block>) -> bool {
        self.judge(ancestry, false).await
    }
}

impl<E, T, S, C, P> Reporter for App<E, T, S, C, P>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    C: Clock + Supervisor + Send + Sync + 'static,
    P: Ord + Clone + Send + Sync + 'static,
{
    type Activity = Update<Block>;

    fn report(&mut self, activity: Update<Block>) -> Feedback {
        match activity {
            Update::Tip(_, height, _) => {
                self.finalized.fetch_max(height.get(), Ordering::AcqRel);
            }
            Update::Block(block, ack) => {
                // A closed queue means the delivery task stopped with the node; dropping the
                // acknowledgement then stops marshal too.
                let _ = self.deliveries.unbounded_send((block, ack));
            }
        }
        Feedback::Ok
    }
}

/// AP3's delivery task: each block to the store, then its acknowledgement, then admission.
async fn deliver<E, T, S, C, P>(
    store: StoreTask<E, T, S>,
    admission: Shared<C, P>,
    mut rx: mpsc::UnboundedReceiver<Delivery>,
) -> Result<(), Fatal>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
    C: Clock + Supervisor,
    P: Ord + Clone,
{
    while let Some((block, ack)) = rx.next().await {
        let block = block.inner().clone();
        if let Err(gap) = store.deliver(&block).await? {
            // Marshal delivers in height order from the store's tip (AP6): a gap is corruption.
            return Err(Fatal(format!("delivery out of order: {gap:?}")));
        }
        ack.acknowledge();
        let senders: Vec<_> = Raw::decode(block.bytes())
            .map_err(|e| Fatal(format!("a delivered block does not decode: {e:?}")))?
            .txs
            .into_iter()
            .map(|tx| tx.sender)
            .collect();
        let shared = store.shared();
        let slot = shared.read().await;
        let Some(store) = slot.as_ref() else {
            return Err(Fatal("the store is gone".into()));
        };
        admission
            .lock()
            .await
            .committed(senders.iter(), store)
            .await
            .map_err(|e| Fatal(format!("{e:?}")))?;
    }
    Ok(())
}

fn now_ms(clock: &impl Clock) -> u64 {
    clock
        .current()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
