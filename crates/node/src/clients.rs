//! The client channels on the ingress network (network T1–T5, PS1; storage P2–P6, Y6; decision
//! 0052): three tasks of the node's context, beside the proof builders.
//!
//! - **Transactions:** each frame, under C1's limit, goes to `Admission::receive` against the
//!   published store. The store's read lock is taken first, then admission's: the order
//!   delivery takes them.
//! - **The verifier:** one task runs `verify_next` under T3's budget. When it returns nothing,
//!   it sleeps [`REFILL`] while transactions wait on the budget, and [`IDLE`] when the queue
//!   is empty.
//! - **Proofs:** each frame goes to the proof ingress. An immediate answer is sent at once. A
//!   queued request's answer becomes a frame through `reply_frame`, whose bundle carries the
//!   anchor's finalization from marshal, or answers `busy` while marshal holds none (Y6).
//!   Each answer is awaited and its frame assembled inside a bounded set of [`WAITING`]
//!   entries, so the loop itself never waits on a lookup. Two limits (Codex 7a round 3): marshal
//!   answers lookups one at a time in its actor, so a slow archive read delays every later
//!   bundle; and while the set is full, the task reads no frame, even one needing no lookup,
//!   and CW's channel drops arrivals (C1): a drop, not `busy` (owner, decision 0052); CW's
//!   `deliver` never waits on a full mailbox, so the transaction channel is not held back. Answers are sent before new frames are read. A reply
//!   over the client's outbound quota is dropped by CW's sender, as CW's resolver drops its
//!   own.
//!
//! A store error, or a proof builder's halt, stops the node. Nothing here grows with network
//! input.

use crate::app::Shared as Admission;
use crate::channels::{Framed, Limits};
use crate::proofs::{self, Certified, Ingress, Received, Service};
use crate::start::{RT0_HEIGHTS, Stop};
use crate::store::{Fatal, StoreTask};
use commonware_p2p::{Receiver, Recipients, Sender};
use commonware_parallel::Strategy;
use commonware_runtime::telemetry::metrics::{Counter, MetricsExt as _};
use commonware_runtime::{Clock, Spawner, Supervisor};
use commonware_storage::translator::OrderedTranslator;
use core::time::Duration;
use futures::future::{self, Either};
use futures::stream::{FuturesUnordered, StreamExt as _};
use futures::{FutureExt as _, pin_mut};
use kestrel_consensus::key::ValidatorKey;
use kestrel_execution::store::Published;
use kestrel_protocol::header::Header;
use std::sync::Arc;

/// How long the verifier sleeps while transactions wait on the budget: its refill granularity
/// (2,000 checks a second, burst 2).
pub const REFILL: Duration = Duration::from_millis(1);
/// How long the verifier sleeps with an empty queue: a transaction waits at most this long for
/// its check to start, against a block every 50 ms or more (BP1).
pub const IDLE: Duration = Duration::from_millis(10);
/// The proof answers awaited at once, each with its frame's assembly: every queued job, every
/// job being built, and one answered but not yet sent. Ingress answers `busy` beyond its queue
/// (P3), so this bound only holds the task back while answers wait to be assembled or sent.
pub const WAITING: usize = proofs::QUEUE + proofs::BUILDERS + 1;

/// The ingress network's two channels (PS1; decision 0052).
pub struct Clients<S, R> {
    pub transactions: (S, R),
    pub proofs: (S, R),
}

/// Serves the client channels until the node must stop, and returns why. `finalization` reads
/// marshal's stored finalization at a height, encoded (`None` when marshal holds none). Every
/// task is a child of `context`.
pub async fn serve<E, T, St, S, R, F, Fut>(
    context: E,
    store: StoreTask<E, T, St>,
    admission: Admission<E, ValidatorKey>,
    clients: Clients<S, R>,
    limits: &Limits,
    finalization: F,
) -> Stop
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock,
    T: OrderedTranslator,
    St: Strategy,
    S: Sender<PublicKey = ValidatorKey>,
    R: Receiver<PublicKey = ValidatorKey>,
    F: Fn(u64) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Option<Vec<u8>>> + Send + 'static,
{
    let Clients {
        transactions: (_, transactions),
        proofs: (reply, requests),
    } = clients;
    let transactions = Framed::new(transactions, limits.transactions);
    let requests = Framed::new(requests, limits.proofs);
    let (service, ingress) =
        Service::new(context.child("proofs"), store.shared(), store.published());
    let builders = context
        .child("builders")
        .spawn(|_| service.run())
        .map(|ended| match ended {
            Ok(Ok(())) => Stop::Corrupt("the proof builders ended".into()),
            Ok(Err(halt)) => Stop::Fatal(Fatal(halt.to_string())),
            Err(e) => Stop::Corrupt(format!("the proof builders ended: {e}")),
        });
    let received = context.child("transactions").spawn({
        let (store, admission) = (store.clone(), admission.clone());
        move |context| receive(context, transactions, store, admission)
    });
    let verifier = context.child("verifier").spawn({
        let store = store.clone();
        move |context| verify(context, store, admission)
    });
    let published = store.published();
    let answers = context
        .child("proof_answers")
        .spawn(move |_| answer(requests, reply, ingress, published, finalization));
    let ended = |name: &'static str| {
        move |ended: Result<Stop, commonware_runtime::Error>| {
            ended.unwrap_or_else(|e| Stop::Corrupt(format!("{name} ended: {e}")))
        }
    };
    let (stop, _, _) = future::select_all([
        builders.boxed(),
        received.map(ended("the transaction channel")).boxed(),
        verifier.map(ended("the verifier")).boxed(),
        answers.map(ended("the proof channel")).boxed(),
    ])
    .await;
    stop
}

/// The published store, borrowed under its read lock; an empty slot is a failed commit.
macro_rules! published_store {
    ($slot:ident, $store:expr) => {
        let shared = $store.shared();
        let $slot = shared.read().await;
        let Some($slot) = $slot.as_ref() else {
            return Stop::Fatal(Fatal("the store is gone".into()));
        };
    };
}

/// T2 and T3 on each transaction frame.
async fn receive<E, T, St, R>(
    context: E,
    mut frames: Framed<R>,
    store: StoreTask<E, T, St>,
    admission: Admission<E, ValidatorKey>,
) -> Stop
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock,
    T: OrderedTranslator,
    St: Strategy,
    R: Receiver<PublicKey = ValidatorKey>,
{
    let dropped: Counter = context.counter(
        "transactions_dropped",
        "transaction frames dropped before their signature check (network T2, T3)",
    );
    loop {
        let Ok((peer, frame)) = frames.recv().await else {
            return Stop::Corrupt("the transaction channel closed".into());
        };
        published_store!(slot, store);
        match admission
            .lock()
            .await
            .receive(peer, frame.as_ref(), slot)
            .await
        {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                dropped.inc();
            }
            Err(e) => return Stop::Fatal(Fatal(format!("admission's state read: {e}"))),
        }
    }
}

/// T3's checks, one at a time under the budget.
async fn verify<E, T, St>(
    context: E,
    store: StoreTask<E, T, St>,
    admission: Admission<E, ValidatorKey>,
) -> Stop
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock,
    T: OrderedTranslator,
    St: Strategy,
{
    loop {
        let (checked, waiting) = {
            published_store!(slot, store);
            let mut admission = admission.lock().await;
            match admission.verify_next(slot).await {
                Ok(checked) => (checked.is_some(), admission.queued() > 0),
                Err(e) => return Stop::Fatal(Fatal(format!("the verifier's state read: {e}"))),
            }
        };
        if !checked {
            context.sleep(if waiting { REFILL } else { IDLE }).await;
        }
    }
}

/// P2–P5 and Y6 on the proof channel. Each queued request's answer is awaited, and its frame
/// assembled (marshal's finalization lookup included), inside the bounded set of awaited
/// answers, so the loop itself only reads frames and sends.
async fn answer<E, S, R, F, Fut>(
    frames: Framed<R>,
    mut sender: S,
    ingress: Ingress<E>,
    published: Published,
    finalization: F,
) -> Stop
where
    E: Clock + Supervisor,
    S: Sender<PublicKey = ValidatorKey>,
    R: Receiver<PublicKey = ValidatorKey>,
    F: Fn(u64) -> Fut,
    Fut: Future<Output = Option<Vec<u8>>>,
{
    let mut frames = frames;
    let ingress = Arc::new(ingress);
    let finalization = Arc::new(finalization);
    let mut waiting = FuturesUnordered::new();
    loop {
        let event = {
            let full = waiting.len() >= WAITING;
            let next = async {
                if full {
                    future::pending().await
                } else {
                    frames.recv().await
                }
            };
            let answered = async {
                match waiting.next().await {
                    Some(answered) => answered,
                    None => future::pending().await,
                }
            };
            pin_mut!(next, answered);
            // An answer ready is sent before the next frame is read.
            match future::select(answered, next).await {
                Either::Left((answered, _)) => Either::Right(answered),
                Either::Right((frame, _)) => Either::Left(frame),
            }
        };
        let (peer, reply) = match event {
            Either::Left(Ok((peer, frame))) => {
                // RT0's bound, the one the retention task prunes to; a block pruned after
                // admission is `expired` from inside the job (P4).
                let b = published.tip().header.height.saturating_sub(RT0_HEIGHTS);
                match ingress.receive(frame.as_ref(), b) {
                    Received::Dropped => continue,
                    Received::Answer(bytes) => (peer, bytes),
                    Received::Queued(mut pending) => {
                        let (ingress, finalization) = (ingress.clone(), finalization.clone());
                        waiting.push(async move {
                            // `None`: the proof failed the node's own check (P5), or the
                            // builders stopped and their halt stops the node.
                            let reply = pending.answer().await?;
                            let certified = async |header: &Header| {
                                let finalization = (*finalization)(header.height).await?;
                                // M1 has one epoch, so no anchor past genesis is terminal
                                // (decision 0033).
                                Some(Certified {
                                    finalization,
                                    committee: None,
                                })
                            };
                            let frame = ingress.reply_frame(pending, reply, certified).await?;
                            Some((peer, frame))
                        });
                        continue;
                    }
                }
            }
            Either::Left(Err(_)) => return Stop::Corrupt("the proof channel closed".into()),
            Either::Right(Some(answered)) => answered,
            Either::Right(None) => continue,
        };
        // A reply over the client's quota is dropped, as CW's resolver drops its own: each
        // answers one request the client sent under the same quota (C1).
        let _ = sender.send(Recipients::One(peer), reply, false);
    }
}

#[cfg(test)]
#[path = "clients_tests.rs"]
pub(crate) mod tests;
