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
    deterministic::Runner::new(config(start))
}

/// The runtime's configuration: a walk that never ends fails the test after an hour of
/// simulated time instead of hanging it.
fn config(start: std::time::SystemTime) -> deterministic::Config {
    deterministic::Config::new()
        .with_start_time(start)
        .with_timeout(Some(Duration::from_secs(3_600)))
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
    node_charged(ctx, f, name, None).await
}

/// A node whose store work is charged `charge` of simulated time (decision 0041, D-2).
async fn node_charged(
    ctx: &Ctx,
    f: &Fixture,
    name: &'static str,
    charge: Option<crate::store::Charge>,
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

fn genesis_digest(f: &Fixture) -> commonware_cryptography::sha256::Digest {
    f.genesis.digest()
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
    /// Every poll, including those after the stream has ended.
    polled: Arc<AtomicUsize>,
    open: Arc<AtomicUsize>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Feed {
    fn new(blocks: &[&Block]) -> Self {
        Self {
            blocks: blocks.iter().map(|b| digested(b)).collect(),
            at: 0,
            taken: Arc::default(),
            polled: Arc::default(),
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

    fn polled(&self) -> usize {
        self.polled.load(Ordering::SeqCst)
    }
}

impl Stream for Feed {
    type Item = Digested<Block>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Option<Self::Item>> {
        self.polled.fetch_add(1, Ordering::SeqCst);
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

/// AP2 through the store: certified, refused (a wrong state root, a context naming the wrong
/// leader, a round its leader does not lead), and certified after reading the ancestry; and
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
        // AP2's context items, which the store checks (BV1): a context naming another round's
        // leader, and one naming a round its leader does not lead. Each is bound to its header,
        // so only the store can refuse it.
        let genesis_digest = f.genesis.digest();
        for (view, by) in [(1, 2), (2, 1)] {
            let mut raw = Raw::decode(b1.bytes()).unwrap();
            raw.context = context(view, &leader(&f.g, by), &genesis_digest);
            raw.header.context_digest = kestrel_protocol::block::context_digest(&raw.context);
            let wrong = Block::new(raw.encode().unwrap().into(), &first_member(&f.g)).unwrap();
            let feed = Feed::new(&[&wrong, &f.genesis]);
            assert!(
                !verify(&mut n.app, &ctx, &wrong, feed).await,
                "view {view} led by {by}"
            );
        }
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
        let verdict = cached.store.certify(b1, &[]).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified));
        let mut cached = cached;
        let feed = Feed::new(&[b3, b2, b1, &f.genesis]);
        assert!(verify(&mut cached.app, &ctx, b3, feed.clone()).await);
        assert_eq!(feed.taken(), 2, "stops at the held block 1");
    });
}

/// Spawns `verify` of `block` on `n`, answering on the returned channel.
fn spawn_verify(
    ctx: &Ctx,
    n: &Node,
    block: &Block,
    feed: Feed,
) -> futures::channel::oneshot::Receiver<bool> {
    let (done, result) = futures::channel::oneshot::channel();
    let (mut app, v, block) = (n.app.clone(), ctx.child("v"), block.clone());
    ctx.child("verifier").spawn(move |_| async move {
        let _ = done.send(verify(&mut app, &v, &block, feed).await);
    });
    result
}

/// AP5: the store changes while marshal's fetch is stalled. The walk looks at the store again
/// every 50 ms and never needs the stalled fetch: the committed block moves to the candidate's
/// parent (with a pause during it) or to the candidate itself, the tip moves after marshal's
/// stream has ended, and another certification caches the missing state at the same committed
/// height, while the fetch stalls or after the stream has ended.
#[test]
fn tip_moves_during_ancestry_fetch() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let [b1, b2, b3] = [&f.blocks[0], &f.blocks[1], &f.blocks[2]];
        // To the candidate's parent, with a pause.
        let n = node(&ctx, &f, "parent").await;
        let feed = Feed::gated(&[b3, b2, b1, &f.genesis], 1);
        let mut result = spawn_verify(&ctx, &n, b3, feed.clone());
        ctx.sleep(Duration::from_millis(10)).await;
        assert_eq!(feed.taken(), 1, "waiting on the ancestry");
        n.store.deliver(b1).await.unwrap().unwrap();
        n.store.deliver(b2).await.unwrap().unwrap();
        n.pause.set(true);
        ctx.sleep(Duration::from_secs(2)).await;
        assert!((&mut result).now_or_never().is_none(), "paused");
        n.pause.set(false);
        assert!(result.await.unwrap());
        assert_eq!(feed.taken(), 1, "the stalled fetch was never needed");
        // To the candidate itself.
        let n = node(&ctx, &f, "candidate").await;
        let feed = Feed::gated(&[b3, b2, b1, &f.genesis], 1);
        let result = spawn_verify(&ctx, &n, b3, feed.clone());
        ctx.sleep(Duration::from_millis(10)).await;
        for b in [b1, b2, b3] {
            n.store.deliver(b).await.unwrap().unwrap();
        }
        assert!(result.await.unwrap());
        // Marshal's stream ends before the store can certify; the tip then moves.
        let n = node(&ctx, &f, "ended").await;
        let mut result = spawn_verify(&ctx, &n, b3, Feed::new(&[b3]));
        ctx.sleep(Duration::from_secs(1)).await;
        assert!((&mut result).now_or_never().is_none(), "waits for the tip");
        n.store.deliver(b1).await.unwrap().unwrap();
        n.store.deliver(b2).await.unwrap().unwrap();
        assert!(result.await.unwrap());
        // Another certification caches the missing state at the same committed height.
        let n = node(&ctx, &f, "cached").await;
        let feed = Feed::gated(&[b3, b2, b1, &f.genesis], 1);
        let result = spawn_verify(&ctx, &n, b3, feed.clone());
        ctx.sleep(Duration::from_millis(10)).await;
        let verdict = n.store.certify(b2, std::slice::from_ref(b1)).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified));
        assert_eq!(n.store.committed(), 0);
        assert!(result.await.unwrap());
        assert_eq!(feed.taken(), 1, "planned again from the cached block 2");
        // The same, after marshal's stream has ended.
        let n = node(&ctx, &f, "cached-ended").await;
        let mut result = spawn_verify(&ctx, &n, b3, Feed::new(&[b3]));
        ctx.sleep(Duration::from_secs(1)).await;
        assert!(
            (&mut result).now_or_never().is_none(),
            "waits for the store"
        );
        let verdict = n.store.certify(b2, std::slice::from_ref(b1)).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified));
        assert!(result.await.unwrap());
        // The committed block moves onto a sibling of block 1: block 3's branch conflicts with
        // it, which the store refuses for good (AP2).
        let n = node(&ctx, &f, "sibling").await;
        let mut raw = Raw::decode(b1.bytes()).unwrap();
        raw.context = context(2, &leader(&f.g, 2), &genesis_digest(&f));
        raw.header.context_digest = kestrel_protocol::block::context_digest(&raw.context);
        let sibling = Block::new(raw.encode().unwrap().into(), &first_member(&f.g)).unwrap();
        let feed = Feed::gated(&[b3, b2, b1, &f.genesis], 1);
        let result = spawn_verify(&ctx, &n, b3, feed.clone());
        ctx.sleep(Duration::from_millis(10)).await;
        n.store.deliver(&sibling).await.unwrap().unwrap();
        feed.open_all();
        assert!(!result.await.unwrap());
    });
}

/// AP4 and AP5 before every fetch: a pause that starts while the walk waits on the store (here
/// behind a delivery charged 2 s) stops the next fetch until it lifts.
#[test]
fn pause_during_store_wait_stops_fetches() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let [b1, b2, b3] = [&f.blocks[0], &f.blocks[1], &f.blocks[2]];
        let clock = Arc::new(ctx.child("charge"));
        let charge: crate::store::Charge = Arc::new(move |work: crate::store::Work| {
            let clock = clock.clone();
            Box::pin(async move { clock.sleep(Duration::from_secs(2 * work.executed)).await })
        });
        let n = node_charged(&ctx, &f, "pause-wait", Some(charge)).await;
        let store = n.store.clone();
        let b1c = b1.clone();
        ctx.child("deliver").spawn(move |_| async move {
            store.deliver(&b1c).await.unwrap().unwrap();
        });
        ctx.sleep(Duration::from_millis(10)).await;
        let feed = Feed::new(&[b3, b2, b1, &f.genesis]);
        let mut result = spawn_verify(&ctx, &n, b3, feed.clone());
        ctx.sleep(Duration::from_millis(100)).await;
        n.pause.set(true);
        ctx.sleep(Duration::from_secs(3)).await;
        assert_eq!(
            n.store.committed(),
            1,
            "the delivery finished during the pause"
        );
        assert_eq!(feed.taken(), 1, "no fetch while paused");
        assert!((&mut result).now_or_never().is_none());
        n.pause.set(false);
        assert!(result.await.unwrap());
    });
}

/// After marshal's stream ends, the walk asks again only once per `RECHECK` (50 ms), not in a
/// loop.
#[test]
fn retries_respect_the_timer_after_the_stream_ends() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let b3 = &f.blocks[2];
        let n = node(&ctx, &f, "timer").await;
        let feed = Feed::new(&[b3]);
        let mut result = spawn_verify(&ctx, &n, b3, feed.clone());
        ctx.sleep(Duration::from_millis(100)).await;
        let before = feed.polled();
        ctx.sleep(Duration::from_secs(1)).await;
        let polls = feed.polled() - before;
        assert!((18..=22).contains(&polls), "{polls} polls in 1 s");
        assert!((&mut result).now_or_never().is_none());
    });
}

/// A store that stops during a stalled walk ends it: no verdict, and no further polling.
#[test]
fn store_stop_ends_a_stalled_walk() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let b3 = &f.blocks[2];
        let n = node(&ctx, &f, "stop").await;
        let feed = Feed::new(&[b3]);
        let mut result = spawn_verify(&ctx, &n, b3, feed.clone());
        ctx.sleep(Duration::from_millis(100)).await;
        // An empty slot is a stopped store.
        let shared = n.store.shared();
        let _store = shared.write().await.take();
        ctx.sleep(Duration::from_millis(100)).await;
        let before = feed.polled();
        ctx.sleep(Duration::from_secs(5)).await;
        assert_eq!(feed.polled(), before, "no polling after the stop");
        assert!((&mut result).now_or_never().is_none(), "no verdict");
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
        let verdict = n.store.certify(built.inner(), &[]).await.unwrap();
        assert!(matches!(verdict, Verdict::Certified));
        // Block 3's view on block 2, whose own parent is out of reach.
        // Nothing is proposed: the walk waits for the tip, and CW cancels it at the leader
        // timeout.
        let unreachable = propose(&mut n.app, &ctx, b3, Feed::new(&[b2]));
        assert!(pending_after(&ctx, unreachable, Duration::from_secs(5)).await);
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
    deterministic::Runner::new(config(start)).start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let b1 = &f.blocks[0];
        let mut n = node(&ctx, &f, "window").await;
        // Block 1 is 2.25 s ahead: pending for the first second.
        let ahead = verify(&mut n.app, &ctx, b1, Feed::new(&[b1, &f.genesis]));
        assert!(pending_after(&ctx, ahead, Duration::from_secs(1)).await);
        assert!(verify(&mut n.app, &ctx, b1, Feed::new(&[b1, &f.genesis])).await);
        assert!(ctx.current() >= UNIX_EPOCH + Duration::from_millis(GENESIS_MS - 750));
    });
}

/// BV2 judges only a fresh proposal: certifying a notarized block (`verify_notarized`, Patch 8)
/// answers at once for a block 20 s behind the clock, which `verify` keeps pending, and for one
/// 2.25 s ahead. Every other check still applies: a wrong state root is refused.
#[test]
fn certifying_skips_the_window() {
    for (start, name) in [
        (GENESIS_MS + 20_000, "behind"),
        (GENESIS_MS - 2_000, "ahead"),
    ] {
        let start = UNIX_EPOCH + Duration::from_millis(start);
        deterministic::Runner::new(config(start)).start(|ctx| async move {
            let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
            let b1 = &f.blocks[0];
            let mut n = node(&ctx, &f, name).await;
            let fresh = verify(&mut n.app, &ctx, b1, Feed::new(&[b1, &f.genesis]));
            assert!(pending_after(&ctx, fresh, Duration::from_millis(500)).await);
            let at = ctx.current();
            let feed = Feed::new(&[b1, &f.genesis]);
            let context = (ctx.child("certify"), b1.context());
            assert!(Application::<Ctx>::verify_notarized(&mut n.app, context, feed).await);
            let took = ctx.current().duration_since(at).unwrap();
            assert!(took < Duration::from_millis(100), "{name}: waited {took:?}");
            let mut raw = Raw::decode(b1.bytes()).unwrap();
            raw.header.state_root = [9; 32].into();
            let bad = Block::new(raw.encode().unwrap().into(), &first_member(&f.g)).unwrap();
            let feed = Feed::new(&[&bad, &f.genesis]);
            let context = (ctx.child("refuse"), bad.context());
            assert!(!Application::<Ctx>::verify_notarized(&mut n.app, context, feed).await);
        });
    }
}

/// AP4 and BV2 are checked again before `verify` answers: a pause that starts, or a window that
/// lapses, while the store is busy holds the answer back.
#[test]
fn verify_rechecks_before_answering() {
    runner().start(|ctx| async move {
        let f = fixture(&ctx, testing_chain::genesis(4, 1)).await;
        let b1 = &f.blocks[0];
        let n = node(&ctx, &f, "recheck").await;
        let start = |name: &'static str| {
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
        let mut paused = start("paused");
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
        // A refusal is held back the same way.
        let mut raw = Raw::decode(b1.bytes()).unwrap();
        raw.header.state_root = [9; 32].into();
        let bad = Block::new(raw.encode().unwrap().into(), &first_member(&f.g)).unwrap();
        let refusing = node(&ctx, &f, "refusing").await;
        let shared = refusing.store.shared();
        let held = shared.write().await;
        let mut refused = spawn_verify(&ctx, &refusing, &bad, Feed::new(&[&bad, &f.genesis]));
        ctx.sleep(Duration::from_millis(10)).await;
        refusing.pause.set(true);
        drop(held);
        ctx.sleep(Duration::from_secs(1)).await;
        assert!(
            (&mut refused).now_or_never().is_none(),
            "held back by the pause"
        );
        refusing.pause.set(false);
        assert!(!refused.await.unwrap());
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
