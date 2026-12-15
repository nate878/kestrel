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
//!   Answers are sent before new frames are read, and at most [`WAITING`] are awaited: while
//!   that many are, the task reads no frame, and CW's channel drops arrivals at its burst (C1).
//!   A reply over its client's quota on the channel is held until the quota allows it
//!   ([`pace`]) instead of being dropped by CW's sender, while the task serves other clients;
//!   held replies count within [`WAITING`]. Every reply passes P5's disabled check just
//!   before it leaves.
//!
//! A store error, or a proof builder's halt, stops the node. Nothing here grows with network
//! input.

use crate::app::Shared as Admission;
use crate::channels::{Framed, Limits};
use crate::proofs::{self, Certified, Ingress, Received, Service};
use crate::start::{RT0_HEIGHTS, Stop};
use crate::store::{Fatal, StoreTask};
use commonware_p2p::{CheckedSender as _, Receiver, Recipients, Sender};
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
use std::time::SystemTime;

/// How long the verifier sleeps while transactions wait on the budget: its refill granularity
/// (2,000 checks a second, burst 2).
pub const REFILL: Duration = Duration::from_millis(1);
/// How long the verifier sleeps with an empty queue: a transaction waits at most this long for
/// its check to start, against a block every 50 ms or more (BP1).
pub const IDLE: Duration = Duration::from_millis(10);
/// The proof answers awaited, and replies held for their clients' quota, at once: every queued
/// job, every job being built, and one more. Ingress answers `busy` beyond its queue (P3), so
/// this bound only holds the task back while answers or held replies wait to be sent.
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
        .spawn(move |context| answer(context, requests, reply, ingress, published, finalization));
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

/// What the proof task handles next.
enum Event<M, A> {
    /// A reply its client's quota held back, now due.
    Due(ValidatorKey, Vec<u8>),
    /// A queued request's answer.
    Answered(A),
    /// A frame from the channel.
    Frame(M),
}

/// P2–P5 and Y6 on the proof channel.
async fn answer<E, S, R, F, Fut>(
    context: E,
    mut frames: Framed<R>,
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
    let mut waiting = FuturesUnordered::new();
    let mut paced = FuturesUnordered::new();
    loop {
        let event = {
            let full = waiting.len() + paced.len() >= WAITING;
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
            let due = async {
                match paced.next().await {
                    Some(due) => due,
                    None => future::pending().await,
                }
            };
            pin_mut!(next, answered, due);
            // Replies due and answers ready go out before the next frame is read.
            match future::select(due, future::select(answered, next)).await {
                Either::Left(((peer, frame), _)) => Event::Due(peer, frame),
                Either::Right((Either::Left((answered, _)), _)) => Event::Answered(answered),
                Either::Right((Either::Right((frame, _)), _)) => Event::Frame(frame),
            }
        };
        let (peer, reply) = match event {
            Event::Due(peer, frame) => (peer, frame),
            Event::Frame(Ok((peer, frame))) => {
                // RT0's bound, the one the retention task prunes to; a block pruned after
                // admission is `expired` from inside the job (P4).
                let b = published.tip().header.height.saturating_sub(RT0_HEIGHTS);
                match ingress.receive(frame.as_ref(), b) {
                    Received::Dropped => continue,
                    Received::Answer(bytes) => (peer, bytes),
                    Received::Queued(mut pending) => {
                        waiting.push(async move {
                            let reply = pending.answer().await;
                            (peer, pending, reply)
                        });
                        continue;
                    }
                }
            }
            Event::Frame(Err(_)) => return Stop::Corrupt("the proof channel closed".into()),
            Event::Answered((peer, pending, Some(reply))) => {
                let certified = async |header: &Header| {
                    let finalization = finalization(header.height).await?;
                    // M1 has one epoch, so no anchor past genesis is terminal (decision 0033).
                    Some(Certified {
                        finalization,
                        committee: None,
                    })
                };
                match ingress.reply_frame(pending, reply, certified).await {
                    Some(bytes) => (peer, bytes),
                    None => continue,
                }
            }
            // No answer: the proof failed the node's own check (P5), or the builders stopped
            // and their halt stops the node.
            Event::Answered((_, _, None)) => continue,
        };
        // P5's flag, checked again just before the reply leaves.
        let Some(reply) = ingress.last_check(reply) else {
            continue;
        };
        if let Err((at, reply)) = try_send(&mut sender, &peer, reply) {
            paced.push(pace(&context, at, peer, reply));
        }
    }
}

/// Sends `frame` to `peer` if the channel's quota allows it now; otherwise gives it back with
/// the time it will. CW's `send` would drop it instead.
fn try_send<S>(
    sender: &mut S,
    peer: &ValidatorKey,
    frame: Vec<u8>,
) -> Result<(), (SystemTime, Vec<u8>)>
where
    S: Sender<PublicKey = ValidatorKey>,
{
    match sender.check(Recipients::One(peer.clone())) {
        Ok(checked) => {
            let _ = checked.send(frame, false);
            Ok(())
        }
        Err(at) => Err((at, frame)),
    }
}

/// A reply held for its client's quota (D-4): due at `at`, when the task tries it again. Each
/// answers one request the client sent under the same quota (C1), and the held replies count
/// within [`WAITING`], so one client's backlog neither grows without bound nor holds back the
/// others' replies.
fn pace<E: Clock>(
    context: &E,
    at: SystemTime,
    peer: ValidatorKey,
    frame: Vec<u8>,
) -> impl Future<Output = (ValidatorKey, Vec<u8>)> + use<E> {
    let due = context.sleep_until(at);
    async move {
        due.await;
        (peer, frame)
    }
}

#[cfg(test)]
#[path = "clients_tests.rs"]
pub(crate) mod tests;
