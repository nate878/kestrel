//! Peers for the state-sync tests: an honest peer's offer and database, and faulty sources
//! wrapping it.

use super::{tests::*, *};
use commonware_codec::EncodeSize as _;
use commonware_parallel::Sequential;
use commonware_runtime::{Clock as _, Supervisor as _};
use commonware_storage::{
    merkle::Location,
    qmdb::{
        any::ordered::variable::Operation,
        sync::{Feedback, Request, Response, Source, source},
    },
    translator::EightCap,
};
use core::ops::Range;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

pub(crate) type TestState = State<Ctx, EightCap, Sequential>;
pub(crate) type TestDb = Db<Ctx, EightCap, Sequential>;
pub(super) type Served = Response<Family, Op, Digest>;

/// Block `n` of the sync chain: 400 updates over 1,000 accounts, so old operations go inactive
/// and the floor moves; or, `growing`, 400 new accounts, so every operation stays in [s, e).
pub(crate) fn big_block(n: u64, growing: bool) -> Changes {
    (0..400)
        .map(|i| {
            let account = if growing {
                n * 400 + i
            } else {
                (n * 400 + i) % 1_000
            };
            (key(account), Some(balance(n * 1_000 + i)))
        })
        .collect()
}

/// A peer's state after genesis and `blocks` big blocks over 1,000 accounts.
pub(super) async fn peer_state(ctx: &Ctx, prefix: &str, blocks: u64) -> TestState {
    chain_state(ctx, prefix, blocks, false).await
}

pub(crate) async fn chain_state(ctx: &Ctx, prefix: &str, blocks: u64, growing: bool) -> TestState {
    let mut state = TestState::create(ctx.child("peer"), &layout(prefix), &genesis())
        .await
        .unwrap();
    for n in 1..=blocks {
        let batch = state.stage(None, &big_block(n, growing)).await.unwrap();
        state = state.apply(batch).await.unwrap();
    }
    state
}

pub(crate) fn offer_of<E>(state: &State<E, EightCap, Sequential>) -> Offer
where
    E: commonware_storage::Context + Spawner,
{
    state.offer()
}

/// An honest peer: its offer and its database as the source.
pub(crate) fn honest<E>(
    state: State<E, EightCap, Sequential>,
) -> (Peer<Db<E, EightCap, Sequential>>, Digest)
where
    E: commonware_storage::Context + Spawner,
{
    let offer = offer_of(&state);
    let header_root = scheme1(&offer.root);
    let peer = Peer {
        offer,
        source: Arc::new(state.db),
    };
    (peer, header_root)
}

/// What a faulty peer does to the honest answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fault {
    /// Every replay batch has its first update's value changed.
    Tamper,
    /// The last commit's floor is changed.
    TamperCommit,
    /// Boundary responses carry a wrong pinned node.
    BadPins,
    /// The last commit's proof claims one leaf more.
    LeafCount,
    /// Never answers.
    Stall,
    /// Answers each request after 5 s.
    Slow,
    /// Answers honestly, counting the operations it serves.
    Count,
    /// Answers with an error.
    Fail,
    /// Delays the lowest outstanding operations request (the engine's tip) until just before
    /// the timeout, and answers the rest at once with 8 operations: valid batches meant to
    /// grow the buffer.
    Greedy,
    /// Delays the boundary request until just before the timeout, and answers operations
    /// requests at once with 8 operations: the engine applies nothing until the boundary
    /// arrives.
    GreedyBoundary,
    /// Answers an operations request with one operation more than asked.
    LongBatch,
    /// Answers the boundary request with an operations response.
    WrongKind,
    /// Answers its first n requests, then fails every request.
    FailAfter(u64),
}

pub(super) struct Faulty {
    inner: Arc<TestDb>,
    fault: Fault,
    /// As the node's resolver does: each faulty answer comes with feedback, and the honest
    /// answer is the next candidate (another peer's).
    then_honest: bool,
    /// The verdicts on the faulty answers, in order, when `then_honest`.
    pub(super) verdicts: Mutex<Vec<commonware_utils::channel::oneshot::Receiver<bool>>>,
    context: Ctx,
    pending: Mutex<BTreeSet<u64>>,
    pub(super) served: std::sync::atomic::AtomicU64,
    pub(super) calls: std::sync::atomic::AtomicU64,
    /// The sync's s, and an upper bound on what a fresh sync held fetched but unapplied.
    start: u64,
    returned: Mutex<Measured>,
}

/// What a faulty peer returned for the replay. CW handles replies one at a time, in the order
/// they arrive, and applies every operation contiguous with its journal tip each time (CW
/// `engine.rs:512-557`); it has at most [`OUTSTANDING`] requests, so at most that many
/// replies are unhandled. When a reply is returned, CW therefore holds at most the
/// operations past the contiguous run of the earlier, handled replies, plus the latest
/// replies, counted whole.
#[derive(Default)]
struct Measured {
    handled: BTreeMap<u64, (u64, usize)>,
    latest: std::collections::VecDeque<(u64, u64, usize)>,
    peak_ops: u64,
    peak_bytes: usize,
}

impl Faulty {
    /// The most operations and bytes a fresh sync held fetched but unapplied.
    pub(super) fn peak(&self) -> (u64, usize) {
        let returned = self.returned.lock().unwrap();
        (returned.peak_ops, returned.peak_bytes)
    }

    fn returned(&self, start: u64, response: &Served) {
        let (len, bytes) = match response {
            Served::Operations { operations, .. } => (
                operations.len() as u64,
                operations.iter().map(|op| op.encode_size()).sum(),
            ),
            Served::Boundary { op, .. } => (1, op.encode_size()),
        };
        let mut returned = self.returned.lock().unwrap();
        returned.latest.push_back((start, start + len, bytes));
        if returned.latest.len() > OUTSTANDING
            && let Some((s, e, b)) = returned.latest.pop_front()
        {
            returned.handled.insert(s, (e, b));
        }
        let (mut prefix, mut ops, mut held) = (self.start, 0, 0);
        for (&s, &(e, b)) in &returned.handled {
            if s <= prefix {
                prefix = prefix.max(e);
            } else {
                ops += e - s;
                held += b;
            }
        }
        for &(s, e, b) in &returned.latest {
            ops += e - s;
            held += b;
        }
        returned.peak_ops = returned.peak_ops.max(ops);
        returned.peak_bytes = returned.peak_bytes.max(held);
    }
}

pub(super) fn faulty(ctx: &Ctx, peer: Peer<TestDb>, fault: Fault) -> Peer<Faulty> {
    build_faulty(ctx, peer, fault, false)
}

/// A faulty source whose every answer has the honest one as its next candidate.
pub(super) fn faulty_then_honest(ctx: &Ctx, peer: Peer<TestDb>, fault: Fault) -> Peer<Faulty> {
    build_faulty(ctx, peer, fault, true)
}

fn build_faulty(ctx: &Ctx, peer: Peer<TestDb>, fault: Fault, then_honest: bool) -> Peer<Faulty> {
    Peer {
        source: Arc::new(Faulty {
            then_honest,
            verdicts: Mutex::default(),
            start: peer.offer.range.start,
            returned: Mutex::default(),
            inner: peer.source,
            fault,
            context: ctx.child("faulty"),
            pending: Mutex::new(BTreeSet::new()),
            served: Default::default(),
            calls: Default::default(),
        }),
        offer: peer.offer,
    }
}

impl Source for Faulty {
    type Family = Family;
    type Digest = Digest;
    type Op = Op;
    type Error = QmdbError;

    async fn serve(&self, request: Request<Family>) -> source::Result<Self> {
        let asked = request;
        let start = *request.start();
        let call = self
            .calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match self.fault {
            Fault::Stall => futures_pending().await,
            Fault::FailAfter(n) if call >= n => return Err(QmdbError::KeyNotFound),
            Fault::GreedyBoundary if matches!(request, Request::Boundary { .. }) => {
                self.context
                    .sleep(REQUEST_TIMEOUT - core::time::Duration::from_millis(1))
                    .await;
            }
            Fault::Fail => return Err(QmdbError::KeyNotFound),
            Fault::Slow => self.context.sleep(core::time::Duration::from_secs(5)).await,
            Fault::Greedy if matches!(request, Request::Operations { .. }) => {
                let lowest = {
                    let mut pending = self.pending.lock().unwrap();
                    pending.insert(start);
                    pending.first() == Some(&start)
                };
                if lowest {
                    self.context
                        .sleep(REQUEST_TIMEOUT - core::time::Duration::from_millis(1))
                        .await;
                }
            }
            _ => {}
        }
        // Short batches are proved as such: the peer asks its database for 8 operations.
        let request = match (self.fault, request) {
            (
                Fault::Greedy | Fault::GreedyBoundary,
                Request::Operations {
                    size,
                    start,
                    max_ops,
                },
            ) => Request::Operations {
                size,
                start,
                max_ops: max_ops.min(commonware_utils::NZU64!(8)),
            },
            (
                Fault::LongBatch,
                Request::Operations {
                    size,
                    start,
                    max_ops,
                },
            ) => Request::Operations {
                size,
                start,
                max_ops: max_ops.saturating_add(1),
            },
            (Fault::WrongKind, Request::Boundary { size, start }) => Request::Operations {
                size,
                start,
                max_ops: commonware_utils::NZU64!(1),
            },
            (_, request) => request,
        };
        let (mut response, _) = self.inner.serve(request).await?;
        if let Served::Operations { operations, .. } = &response {
            self.served.fetch_add(
                operations.len() as u64,
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        self.pending.lock().unwrap().remove(&start);
        match (&mut response, self.fault) {
            (Served::Operations { operations, .. }, Fault::Tamper) => {
                if let Some(Operation::Update(update)) = operations
                    .iter_mut()
                    .find(|op| matches!(op, Operation::Update(_)))
                {
                    update.value[0] ^= 1;
                }
            }
            (Served::Operations { operations, .. }, Fault::TamperCommit) => {
                if let Some(Operation::Commit(_, floor)) = operations.last_mut() {
                    *floor = Location::new(**floor + 1);
                }
            }
            (Served::Operations { proof, .. }, Fault::LeafCount)
                if request.max_ops().get() == 1 =>
            {
                proof.leaves = Location::new(*proof.leaves + 1);
            }
            (Served::Boundary { pinned_nodes, .. }, Fault::BadPins) => {
                if let Some(first) = pinned_nodes.first_mut() {
                    *first = Digest::from([7; 32]);
                }
            }
            _ => {}
        }
        if self.then_honest {
            use commonware_utils::channel::{mpsc, oneshot};
            let (honest, _) = self.inner.serve(asked).await?;
            let (verdict, judged) = oneshot::channel();
            let (candidates, next) = mpsc::channel(1);
            let (honest_verdict, _) = oneshot::channel();
            let _ = candidates.try_send((honest, honest_verdict));
            self.verdicts.lock().unwrap().push(judged);
            return Ok((response, Some(Feedback::new(verdict, next))));
        }
        // The first request is the last-commit check, outside the replay (Y1.2).
        if call > 0 {
            self.returned(start, &response);
        }
        Ok((response, None))
    }
}

/// A future that never completes.
pub(super) async fn futures_pending() {
    core::future::pending::<()>().await
}

pub(super) async fn sync_from<P>(
    ctx: &Ctx,
    prefix: &str,
    state_root: &Digest,
    peer: Peer<P>,
) -> Result<TestState, SyncError>
where
    P: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
{
    TestState::sync(ctx.child("sync"), &layout(prefix), state_root, peer).await
}

pub(super) fn clone_peer(peer: &Peer<TestDb>, source: Arc<TestDb>) -> Peer<TestDb> {
    Peer {
        offer: peer.offer.clone(),
        source,
    }
}

pub(super) fn with_range(
    peer: &Peer<TestDb>,
    source: Arc<TestDb>,
    range: Range<u64>,
) -> Peer<TestDb> {
    let mut peer = clone_peer(peer, source);
    peer.offer.range = range;
    peer
}

pub(super) fn ordered_update(
    key: Key,
    value: Value,
) -> commonware_storage::qmdb::any::ordered::Update<Key, Encoding> {
    commonware_storage::qmdb::any::ordered::Update {
        key: key.clone(),
        value,
        next_key: key,
    }
}
