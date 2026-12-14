//! The application (execution AP1–AP5), against a store writer on a test store.

use super::*;
use crate::pool::Checked;
use crate::store::{StoreTask, Verdict};
use commonware_consensus::CertifiableBlock as _;
use commonware_consensus::types::{Epoch, Height, Round, View};
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, deterministic};
use commonware_storage::translator::EightCap;
use commonware_utils::sync::Mutex;
use core::pin::Pin;
use core::task::{Context as TaskContext, Poll, Waker};
use futures::{FutureExt as _, Stream};
use kestrel_consensus::key::ValidatorKey;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey, SIGNATURE_LEN};
use kestrel_crypto::context::{CompositeContext, CompositeRole};
use kestrel_execution::ledger::validity::Chain;
use kestrel_execution::store::testing::{TestStore, layout};
use kestrel_execution::store::testing_chain::{self, context, leader};
use kestrel_protocol::genesis::Genesis;
use kestrel_protocol::header::HeaderM1;
use kestrel_protocol::tx::{Transaction, Transfer};
use std::sync::atomic::AtomicUsize;

type Ctx = deterministic::Context;
type Writer = StoreTask<Ctx, EightCap, Sequential>;
type TestApp = App<Ctx, EightCap, Sequential, Ctx, u16>;

/// Genesis's time in the test chain (`testing_chain::genesis`).
const GENESIS_MS: u64 = 1_765_000_000_000;

/// A deterministic runtime whose clock starts at genesis's time (BV2 reads it).
fn runner() -> deterministic::Runner {
    let start = UNIX_EPOCH + Duration::from_millis(GENESIS_MS);
    deterministic::Runner::new(deterministic::Config::new().with_start_time(start))
}

fn first_member(g: &Genesis) -> ValidatorKey {
    let admitted = kestrel_execution::genesis::admit(g).unwrap();
    admitted.committee().members()[0].key.clone()
}

struct Fixture {
    g: Genesis,
    chain: Chain,
    genesis: Block,
    /// Blocks 1 to 3, empty, 250 ms apart, built by a reference store.
    blocks: Vec<Block>,
}

async fn fixture(ctx: &Ctx, g: Genesis) -> Fixture {
    let chain = Chain::of(&g.encode()).unwrap();
    let first = first_member(&g);
    let mut store = TestStore::create(ctx.child("reference"), &layout("ref"), &g.encode())
        .await
        .unwrap();
    let retained = store.retained(0).await.unwrap().unwrap();
    let header = HeaderM1::decode(&retained.header).unwrap();
    let genesis = Raw {
        header,
        context: Vec::new(),
        txs: Vec::new(),
    };
    let genesis = Block::genesis(&genesis.encode().unwrap(), &first).unwrap();
    let mut parent = header;
    let mut blocks = Vec::new();
    for view in 1..=3 {
        let bytes = context(view, &leader(&g, view), &parent.digest());
        let built;
        (store, built) = store
            .build(
                &chain,
                &parent.digest(),
                &bytes,
                parent.timestamp_ms + 250,
                [],
            )
            .await
            .unwrap();
        let built = built.unwrap();
        parent = Raw::decode(&built).unwrap().header;
        blocks.push(Block::new(built.into(), &first).unwrap());
    }
    Fixture {
        g,
        chain,
        genesis,
        blocks,
    }
}

struct Node {
    app: TestApp,
    store: Writer,
    admission: Shared<Ctx, u16>,
    pause: Pause,
}

/// A node on a fresh store of the fixture's genesis.
async fn node(ctx: &Ctx, f: &Fixture, name: &'static str) -> Node {
    node_charged(ctx, f, name, None, 1).await
}

/// A node whose store work is charged `charge` of simulated time (decision 0041, D-2).
async fn node_charged(
    ctx: &Ctx,
    f: &Fixture,
    name: &'static str,
    charge: Option<crate::store::Charge>,
    slots: usize,
) -> Node {
    let store = TestStore::create(ctx.child("node"), &layout(name), &f.g.encode())
        .await
        .unwrap();
    let (store, _stop) = StoreTask::new(
        ctx.child("store"),
        store,
        Chain::of(&f.g.encode()).unwrap(),
        first_member(&f.g),
        charge,
    );
    let store = store.with_slots(slots);
    let admission = Arc::new(AsyncMutex::new(Admission::new(
        ctx.child("admission"),
        *f.chain.params(),
    )));
    let pause = Pause::default();
    let (app, _delivery) = App::new(
        ctx.child("app"),
        store.clone(),
        admission.clone(),
        pause.clone(),
    );
    Node {
        app,
        store,
        admission,
        pause,
    }
}

fn digested(b: &Block) -> Digested<Block> {
    Digested::precomputed(b.clone(), b.digest())
}

/// Marshal's ancestry stream, newest first, that counts what it yields and yields no more than
/// `open` blocks until it is opened further.
#[derive(Clone)]
struct Feed {
    blocks: Vec<Digested<Block>>,
    at: usize,
    taken: Arc<AtomicUsize>,
    open: Arc<AtomicUsize>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Feed {
    fn new(blocks: &[&Block]) -> Self {
        Self {
            blocks: blocks.iter().map(|b| digested(b)).collect(),
            at: 0,
            taken: Arc::default(),
            open: Arc::new(AtomicUsize::new(usize::MAX)),
            waker: Arc::default(),
        }
    }

    fn gated(blocks: &[&Block], open: usize) -> Self {
        let feed = Self::new(blocks);
        feed.open.store(open, Ordering::SeqCst);
        feed
    }

    fn open_all(&self) {
        self.open.store(usize::MAX, Ordering::SeqCst);
        if let Some(w) = self.waker.lock().take() {
            w.wake();
        }
    }

    fn taken(&self) -> usize {
        self.taken.load(Ordering::SeqCst)
    }
}

impl Stream for Feed {
    type Item = Digested<Block>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Option<Self::Item>> {
        if self.at >= self.open.load(Ordering::SeqCst) {
            *self.waker.lock() = Some(cx.waker().clone());
            return Poll::Pending;
        }
        let next = self.blocks.get(self.at).cloned();
        if next.is_some() {
            self.at += 1;
            self.taken.fetch_add(1, Ordering::SeqCst);
        }
        Poll::Ready(next)
    }
}

impl Ancestry<Block> for Feed {
    fn peek(&self) -> Option<&Digested<Block>> {
        self.blocks.get(self.at)
    }
}

async fn verify(app: &mut TestApp, ctx: &Ctx, block: &Block, feed: Feed) -> bool {
    Application::<Ctx>::verify(app, (ctx.child("verify"), block.context()), feed).await
}

async fn propose(app: &mut TestApp, ctx: &Ctx, at: &Block, feed: Feed) -> Option<Digested<Block>> {
    Application::<Ctx>::propose(app, (ctx.child("propose"), at.context()), feed, ()).await
}

/// Whether `fut` is still pending after `wait` of the runtime's time.
async fn pending_after<F: Future>(ctx: &Ctx, fut: F, wait: Duration) -> bool {
    futures::select! {
        _ = fut.fuse() => false,
        _ = ctx.sleep(wait).fuse() => true,
    }
}

/// AP2 through the store: certified, refused, and certified after reading the ancestry; and
/// BV2: pending, never false, for a block 10 s behind the clock.
#[test]
fn verify_verdicts() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let [b1, b2, b3] = [&f.blocks[0], &f.blocks[1], &f.blocks[2]];
        let mut n = node(&ctx, &f, "verdicts").await;
        let mut raw = Raw::decode(b1.bytes()).unwrap();
        raw.header.state_root = [9; 32].into();
        let bad = Block::new(raw.encode().unwrap().into(), &first_member(&f.g)).unwrap();
        assert!(!verify(&mut n.app, &ctx, &bad, Feed::new(&[&bad, &f.genesis])).await);
        let mut fresh = node(&ctx, &f, "fresh").await;
        assert!(verify(&mut fresh.app, &ctx, b2, Feed::new(&[b2, b1, &f.genesis])).await);
        assert!(verify(&mut n.app, &ctx, b1, Feed::new(&[b1, &f.genesis])).await);
        // Ten seconds and more behind the clock: pending.
        ctx.sleep(Duration::from_secs(11)).await;
        let late = verify(&mut n.app, &ctx, b3, Feed::new(&[b3, b2, b1]));
        assert!(pending_after(&ctx, late, Duration::from_secs(5)).await);
    });
}

/// Requirement 1: the ancestry is read only past what the store holds, and never below the
/// committed block.
#[test]
fn ancestry_read_only_as_deep_as_needed() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let [b1, b2, b3] = [&f.blocks[0], &f.blocks[1], &f.blocks[2]];
        let mut n = node(&ctx, &f, "deep").await;
        let feed = Feed::new(&[b1, &f.genesis]);
        assert!(verify(&mut n.app, &ctx, b1, feed.clone()).await);
        assert_eq!(feed.taken(), 1, "the block alone");
        let feed = Feed::new(&[b2, b1, &f.genesis]);
        assert!(verify(&mut n.app, &ctx, b2, feed.clone()).await);
        assert_eq!(feed.taken(), 1, "its parent is held");
        let mut fresh = node(&ctx, &f, "fresh").await;
        let feed = Feed::new(&[b3, b2, b1, &f.genesis]);
        assert!(verify(&mut fresh.app, &ctx, b3, feed.clone()).await);
        assert_eq!(feed.taken(), 3, "down to height 1, never genesis");
        // A cached grandparent: verifying block 3 reads block 2 alone.
        let cached = node(&ctx, &f, "cached").await;
        let verdict = cached.store.certify(b1, &[], 1).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified));
        let mut cached = cached;
        let feed = Feed::new(&[b3, b2, b1, &f.genesis]);
        assert!(verify(&mut cached.app, &ctx, b3, feed.clone()).await);
        assert_eq!(feed.taken(), 2, "stops at the held block 1");
    });
}

/// AP5: the committed block moves to the candidate's parent while the ancestry is read, and a
/// pause holds the walk; the verification then certifies on the new tip.
#[test]
fn tip_moves_during_ancestry_fetch() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let [b1, b2, b3] = [&f.blocks[0], &f.blocks[1], &f.blocks[2]];
        let n = node(&ctx, &f, "moves").await;
        let feed = Feed::gated(&[b3, b2, b1, &f.genesis], 1);
        let (done, result) = futures::channel::oneshot::channel();
        ctx.child("verifier").spawn({
            let (mut app, ctx2, b3, feed) =
                (n.app.clone(), ctx.child("v"), b3.clone(), feed.clone());
            move |_| async move {
                let _ = done.send(verify(&mut app, &ctx2, &b3, feed).await);
            }
        });
        ctx.sleep(Duration::from_millis(10)).await;
        assert_eq!(feed.taken(), 1, "waiting on the ancestry");
        // The tip moves on the same branch, to the candidate's parent.
        n.store.deliver(b1).await.unwrap().unwrap();
        n.store.deliver(b2).await.unwrap().unwrap();
        n.pause.set(true);
        feed.open_all();
        let mut result = result;
        ctx.sleep(Duration::from_secs(2)).await;
        assert!((&mut result).now_or_never().is_none(), "paused");
        n.pause.set(false);
        assert!(result.await.unwrap());
    });
}

/// AP4: while paused, `propose` returns nothing and `verify` stays pending; the watcher's rule.
#[test]
fn clock_jump_abstains() {
    use crate::clock::{TICK, jumped};
    let t0 = UNIX_EPOCH + Duration::from_secs(1_000);
    assert!(!jumped(t0, t0 + Duration::from_millis(1_900), TICK));
    assert!(
        jumped(t0, t0 + Duration::from_millis(2_100), TICK),
        "forward"
    );
    assert!(jumped(t0, t0 - Duration::from_millis(1), TICK), "backward");
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let b1 = &f.blocks[0];
        let mut n = node(&ctx, &f, "pause").await;
        n.pause.set(true);
        assert!(
            propose(&mut n.app, &ctx, b1, Feed::new(&[&f.genesis]))
                .await
                .is_none()
        );
        let paused = verify(&mut n.app, &ctx, b1, Feed::new(&[b1, &f.genesis]));
        assert!(pending_after(&ctx, paused, Duration::from_secs(2)).await);
        n.pause.set(false);
        assert!(verify(&mut n.app, &ctx, b1, Feed::new(&[b1, &f.genesis])).await);
    });
}

/// A proposal dropped while it waits leaves nothing behind, and the next one builds.
#[test]
fn propose_is_cancellation_safe() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let b1 = &f.blocks[0];
        let mut n = node(&ctx, &f, "cancel").await;
        let mut other = n.app.clone();
        let mut first = Box::pin(propose(&mut other, &ctx, b1, Feed::new(&[&f.genesis])));
        assert!((&mut first).now_or_never().is_none());
        drop(first);
        let built = propose(&mut n.app, &ctx, b1, Feed::new(&[&f.genesis]))
            .await
            .unwrap();
        assert_eq!(built.inner().header().height, 1);
        assert!(
            built.inner().header().timestamp_ms >= GENESIS_MS + 50,
            "BP1"
        );
    });
}

/// Requirement 3: the leader returns only a block its own store certified, and nothing when
/// the parent cannot be reached or the node is more than 64 heights behind (AP5).
#[test]
fn leader_proposes_nothing_refused() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let [b1, b2, b3] = [&f.blocks[0], &f.blocks[1], &f.blocks[2]];
        let mut n = node(&ctx, &f, "leader").await;
        let built = propose(&mut n.app, &ctx, b1, Feed::new(&[&f.genesis]))
            .await
            .unwrap();
        let verdict = n.store.certify(built.inner(), &[], 1).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified));
        // Block 3's view on block 2, whose own parent is out of reach.
        assert!(
            propose(&mut n.app, &ctx, b3, Feed::new(&[b2]))
                .await
                .is_none()
        );
        // Marshal finalized 65 heights above the committed block.
        let round = Round::new(Epoch::zero(), View::zero());
        let _ = Reporter::report(&mut n.app, Update::Tip(round, Height::new(65), b1.digest()));
        assert!(
            propose(&mut n.app, &ctx, b1, Feed::new(&[&f.genesis]))
                .await
                .is_none()
        );
    });
}

/// AP3: no acknowledgement before the store has committed the block.
#[test]
fn delivery_acknowledges_after_commit() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let mut n = node(&ctx, &f, "ack").await;
        let shared = n.store.shared();
        let held = shared.write().await;
        let (ack, mut waiter) = Exact::handle();
        let _ = Reporter::report(&mut n.app, Update::Block(digested(&f.blocks[0]), ack));
        ctx.sleep(Duration::from_millis(100)).await;
        assert!((&mut waiter).now_or_never().is_none());
        assert_eq!(n.store.committed(), 0);
        drop(held);
        waiter.await.unwrap();
        assert_eq!(n.store.committed(), 1);
    });
}

/// T5: a delivered block's senders leave the pool.
#[test]
fn delivery_feeds_admission() {
    runner().start(|ctx| async move {
        let mut g = testing_chain::genesis(4, 1);
        let wallet = g.accounts.iter_mut().find(|a| a.keys.is_some()).unwrap();
        wallet.balance = 1_000_000_000_000;
        let sender = wallet.address;
        let f = fixture(&ctx, g).await;
        let mut n = node(&ctx, &f, "feeds").await;
        let key =
            CompositeSigningKey::from_bytes(&[7; 64], CompositePurpose::AccountSpending).unwrap();
        let params = f.chain.params();
        let mut tx = Transaction {
            chain_id: params.chain_id,
            sender,
            nonce: 0,
            recent: f.genesis.digest(),
            max_fee_per_byte: params.fee_per_byte,
            tip: 0,
            keys: None,
            transfer: Transfer {
                recipient: sender,
                amount: 1,
                reference: 0,
            },
            signature: [0; SIGNATURE_LEN],
        };
        let signing = CompositeContext::new(CompositeRole::Tx, &tx.chain_id);
        tx.signature = key.sign(&signing, &tx.message()).unwrap();
        {
            let shared = n.store.shared();
            let slot = shared.read().await;
            let store = slot.as_ref().unwrap();
            let mut admission = n.admission.lock().await;
            admission
                .receive(1, &tx.encode(), store)
                .await
                .unwrap()
                .unwrap();
            let checked = loop {
                if let Some((_, _, checked)) = admission.verify_next(store).await.unwrap() {
                    break checked;
                }
                ctx.sleep(Duration::from_millis(1)).await;
            };
            assert!(matches!(checked, Checked::Pooled(_)), "{checked:?}");
            assert_eq!(admission.candidates().len(), 1);
        }
        let b1 = &f.blocks[0];
        let built = propose(&mut n.app, &ctx, b1, Feed::new(&[&f.genesis]))
            .await
            .unwrap();
        assert_eq!(Raw::decode(built.inner().bytes()).unwrap().txs.len(), 1);
        let (ack, waiter) = Exact::handle();
        let _ = Reporter::report(&mut n.app, Update::Block(built, ack));
        waiter.await.unwrap();
        ctx.sleep(Duration::from_millis(10)).await;
        assert!(n.admission.lock().await.candidates().is_empty());
    });
}

/// BV2: a block more than 1 s ahead of the clock stays pending, then verifies once the clock
/// brings it in range.
#[test]
fn proposal_time_window() {
    let start = UNIX_EPOCH + Duration::from_millis(GENESIS_MS - 2_000);
    deterministic::Runner::new(deterministic::Config::new().with_start_time(start)).start(
        |ctx| async move {
            let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
            let b1 = &f.blocks[0];
            let mut n = node(&ctx, &f, "window").await;
            // Block 1 is 2.25 s ahead: pending for the first second.
            let ahead = verify(&mut n.app, &ctx, b1, Feed::new(&[b1, &f.genesis]));
            assert!(pending_after(&ctx, ahead, Duration::from_secs(1)).await);
            assert!(verify(&mut n.app, &ctx, b1, Feed::new(&[b1, &f.genesis])).await);
            assert!(ctx.current() >= UNIX_EPOCH + Duration::from_millis(GENESIS_MS - 750));
        },
    );
}

/// The sim's cost of executing one block near the cap (decision 0037; `EXEC_COST`).
const EXEC_MS: u64 = 33;

/// Decision 0042's measurement. Sixteen stale verifications (views 1 to 16, sibling blocks on
/// genesis, each executing one block at `EXEC_MS`) wait for the store when the current view's
/// (17) arrives. Returns its latency with `slots` store slots.
fn latency_behind_backlog(slots: usize) -> Duration {
    const STALE: u64 = 16;
    runner().start(|ctx| async move {
        let g = testing_chain::genesis(4, 1);
        let f = fixture(&ctx, g).await;
        let chain = Chain::of(&f.g.encode()).unwrap();
        let first = first_member(&f.g);
        let mut reference = TestStore::create(ctx.child("siblings"), &layout("sib"), &f.g.encode())
            .await
            .unwrap();
        let parent = f.genesis.header();
        let mut siblings = Vec::new();
        for view in 1..=STALE + 1 {
            let bytes = context(view, &leader(&f.g, view), &parent.digest());
            let built;
            (reference, built) = reference
                .build(
                    &chain,
                    &parent.digest(),
                    &bytes,
                    parent.timestamp_ms + 250,
                    [],
                )
                .await
                .unwrap();
            siblings.push(Block::new(built.unwrap().into(), &first).unwrap());
        }
        let charge: crate::store::Charge = {
            let ctx = ctx.child("charge");
            Arc::new(move |n| {
                let ctx = ctx.child("sleep");
                Box::pin(async move { ctx.sleep(Duration::from_millis(EXEC_MS * n)).await })
            })
        };
        let n = node_charged(&ctx, &f, "backlog", Some(charge), slots).await;
        let app = n.app.clone();
        let mut stale = Vec::new();
        for b in &siblings[..STALE as usize] {
            let (mut app, b, genesis, v) =
                (app.clone(), b.clone(), f.genesis.clone(), ctx.child("v"));
            stale.push(ctx.child("stale").spawn(move |_| async move {
                verify(&mut app, &v, &b, Feed::new(&[&b, &genesis])).await
            }));
            ctx.sleep(Duration::from_micros(10)).await;
        }
        let start = ctx.current();
        let current = &siblings[STALE as usize];
        let mut app2 = app.clone();
        assert!(verify(&mut app2, &ctx, current, Feed::new(&[current, &f.genesis])).await);
        let latency = ctx.current().duration_since(start).unwrap();
        for h in stale {
            assert!(h.await.unwrap(), "every stale verification still certifies");
        }
        latency
    })
}

/// F6: the current view's verification waits behind at most the one store call already
/// running, never behind the stale backlog; more slots only lengthen its wait.
#[test]
fn current_view_never_waits_behind_stale() {
    let one = latency_behind_backlog(1);
    let two = latency_behind_backlog(2);
    let four = latency_behind_backlog(4);
    let all = latency_behind_backlog(usize::MAX);
    println!("slots 1: {one:?}; 2: {two:?}; 4: {four:?}; unbounded (arrival order): {all:?}");
    assert!(one <= Duration::from_millis(2 * EXEC_MS), "{one:?}");
    assert!(two > one && four > two && all > four);
}

/// AP4 and BV2 are checked again before `verify` answers: a pause that starts, or a window that
/// lapses, while the store is busy holds the answer back.
#[test]
fn verify_rechecks_before_answering() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let b1 = &f.blocks[0];
        let n = node(&ctx, &f, "recheck").await;
        let spawn_verify = |name: &'static str| {
            let (mut app, v, b1, g) = (
                n.app.clone(),
                ctx.child(name),
                b1.clone(),
                f.genesis.clone(),
            );
            let (done, result) = futures::channel::oneshot::channel();
            ctx.child("verifier").spawn(move |_| async move {
                let _ = done.send(verify(&mut app, &v, &b1, Feed::new(&[&b1, &g])).await);
            });
            result
        };
        // Paused while the store is held.
        let shared = n.store.shared();
        let held = shared.write().await;
        let mut paused = spawn_verify("paused");
        ctx.sleep(Duration::from_millis(10)).await;
        n.pause.set(true);
        drop(held);
        ctx.sleep(Duration::from_secs(1)).await;
        assert!(
            (&mut paused).now_or_never().is_none(),
            "held back by the pause"
        );
        n.pause.set(false);
        assert!(paused.await.unwrap());
        // Ten seconds behind by the time the store is free: pending.
        let mut late = node(&ctx, &f, "late").await;
        let shared = late.store.shared();
        let held = shared.write().await;
        let (mut app, v, b, g) = (
            late.app.clone(),
            ctx.child("late"),
            b1.clone(),
            f.genesis.clone(),
        );
        let (done, mut result) = futures::channel::oneshot::channel();
        ctx.child("verifier").spawn(move |_| async move {
            let _ = done.send(verify(&mut app, &v, &b, Feed::new(&[&b, &g])).await);
        });
        ctx.sleep(Duration::from_secs(11)).await;
        drop(held);
        ctx.sleep(Duration::from_secs(2)).await;
        assert!(
            (&mut result).now_or_never().is_none(),
            "BV2 lapsed during the wait"
        );
        let _ = &mut late;
    });
}
