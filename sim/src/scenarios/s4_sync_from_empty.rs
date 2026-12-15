//! T13 (storage spec Y5, Y6): sync from empty storage. Seven members run and execute the chain.
//! An empty node hands over to member 0's tip X, keeping a 24-height window, from the members'
//! stores served while they go on committing (Y6). It is killed mid-state-sync and
//! mid-backfill and resumes; faulty peers are refused; the store then opens at X and serves
//! proofs the wallet verifies.

use std::num::NonZeroU64;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use commonware_cryptography::sha256::Digest;
use commonware_parallel::Sequential;
use commonware_runtime::{Clock as _, Runner as _, Spawner as _, Supervisor as _, deterministic};
use commonware_storage::qmdb::sync::{Request, Response, Source, source};
use commonware_storage::translator::EightCap;
use commonware_utils::sync::{AsyncRwLock, Mutex};
use kestrel_execution::history::SyncReject;
use kestrel_execution::state::{Family, Key, Layout, Offer, Op, Peer, Reject, SyncError};
use kestrel_execution::store::{
    BackfillReject, Backfilled, Finished, Handover, Kept, Retained, retention,
};
use kestrel_node::proofs::{Reply, Request as Query, Service};
use kestrel_protocol::{header::Header, state::scheme1};
use kestrel_wallet::proof::{Anchor, ReceiptProof, StateProof};

use crate::coded::ns::Ns;
use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::network::Home;

const SEED: u64 = 0x5713;
/// The retention window at X: b = X.height + 1 − 24.
const WINDOW: u64 = 24;
/// Blocks per backfill response.
const BATCH: u64 = 4;
const STEP: Duration = Duration::from_millis(5);

type Handing = Handover<deterministic::Context, EightCap, Sequential>;
/// A member's store as the node shares it.
type Shared = kestrel_node::proofs::Shared<Ns, EightCap, Sequential>;

/// A member's store served as a sync peer (Y6): each request waits `delay`, operations
/// batches are cut to `cap`, and the operations served are counted. With `tamper_last`, the
/// last-commit probe (one operation at e − 1) is answered with the operation at e − 2 and its
/// proof.
struct Served {
    store: Shared,
    context: deterministic::Context,
    delay: Duration,
    cap: Option<NonZeroU64>,
    tamper_last: bool,
    ops: Arc<AtomicU64>,
}

impl Source for Served {
    type Family = Family;
    type Digest = Digest;
    type Op = Op;
    type Error = <Shared as Source>::Error;

    async fn serve(&self, request: Request<Family>) -> source::Result<Self> {
        self.context.sleep(self.delay).await;
        let request = match request {
            Request::Operations {
                size,
                start,
                max_ops,
            } if self.tamper_last && max_ops == NonZeroU64::MIN && *start + 1 == *size => {
                Request::Operations {
                    size,
                    start: start - 1,
                    max_ops,
                }
            }
            Request::Operations {
                size,
                start,
                max_ops,
            } => Request::Operations {
                size,
                start,
                max_ops: self.cap.map_or(max_ops, |cap| max_ops.min(cap)),
            },
            boundary => boundary,
        };
        let (response, feedback) = self.store.serve(request).await?;
        let served = match &response {
            Response::Operations { operations, .. } => operations.len() as u64,
            Response::Boundary { .. } => 1,
        };
        self.ops.fetch_add(served, Ordering::Relaxed);
        Ok((response, feedback))
    }
}

fn peer(context: &deterministic::Context, store: &Shared, offer: Offer, cap: u64) -> Peer<Served> {
    Peer {
        offer,
        source: Arc::new(Served {
            store: store.clone(),
            context: context.child("peer"),
            delay: Duration::from_millis(20),
            cap: NonZeroU64::new(cap),
            tamper_last: false,
            ops: Arc::new(AtomicU64::new(0)),
        }),
    }
}

/// One backfill response from `store`: up to [`BATCH`] blocks from `next` down, never below b.
async fn response(store: &Shared, next: u64, b: u64) -> Vec<Retained> {
    assert!(next >= b, "block {next} below b = {b} was asked for");
    let slot = store.read().await;
    let member = slot.as_ref().expect("the member's store");
    let mut blocks = Vec::new();
    for height in (next.saturating_sub(BATCH - 1).max(b)..=next).rev() {
        assert!(height >= b, "block {height} below b = {b} was asked for");
        let block = member.retained(height).await.expect("the member's archive");
        blocks.push(block.expect("a retained block"));
    }
    blocks
}

/// Where the backfill got to: responses accepted, and the lowest height held.
#[derive(Default)]
struct Progress {
    responses: u64,
    lowest: Option<u64>,
}

/// Backfills from `store` until the archive holds b … X, recording progress; each response
/// waits `delay`. A refused response stops the scenario.
async fn backfill(
    context: &deterministic::Context,
    mut handover: Handing,
    store: &Shared,
    b: u64,
    progress: &Mutex<Progress>,
) -> Handing {
    while let Some(next) = handover.next() {
        context.sleep(Duration::from_millis(100)).await;
        let blocks = response(store, next, b).await;
        let lowest = blocks.last().map(|_| next.saturating_sub(BATCH - 1).max(b));
        handover = match handover.backfill(blocks).await.expect("backfill") {
            Backfilled::Accepted(handover) => handover,
            Backfilled::Refused(_, reject) => unreachable!("an honest response: {reject:?}"),
        };
        let mut progress = progress.lock();
        progress.responses += 1;
        progress.lowest = lowest;
    }
    handover
}

/// Peers that each fail one of Y1's checks: a wrong r, a bad witness, an unaligned start, and
/// an honest offer whose last-commit proof is for another operation. `other` is an honest
/// offer at another height.
fn faulty(
    context: &deterministic::Context,
    store: &Shared,
    x: &Offer,
    other: &Offer,
) -> Vec<Peer<Served>> {
    let range = x.range.clone();
    [
        Offer {
            root: other.root,
            ..x.clone()
        },
        Offer {
            witness: other.witness.clone(),
            ..x.clone()
        },
        Offer {
            range: range.start + 1..range.end,
            ..x.clone()
        },
        x.clone(),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, offer)| {
        let mut peer = peer(context, store, offer, 0);
        if i == 3 {
            Arc::get_mut(&mut peer.source)
                .expect("a new peer")
                .tamper_last = true;
        }
        peer
    })
    .collect()
}

async fn wait(
    context: &deterministic::Context,
    limit: Duration,
    what: &str,
    done: impl Fn() -> bool,
) {
    let mut waited = Duration::ZERO;
    while !done() {
        assert!(waited < limit, "{what}: not within {limit:?}");
        context.sleep(STEP).await;
        waited += STEP;
    }
}

#[test]
fn t13_sync_from_empty_storage() {
    runner(SEED, Duration::from_secs(600)).start(|context| async move {
        let n = 7;
        let mut sim = Coded::new(
            context,
            Validators::equal(n),
            Home::healthy(SEED),
            Load::LOADED,
        )
        .await;
        let context = sim.context.child("t13");
        sim.start_all().await;
        let members: Vec<Shared> = (0..n)
            .map(|i| sim.store(i).expect("running").shared())
            .collect();
        let height = |sim: &Coded| sim.tip(0).map_or(0, |t| t.height);
        while height(&sim) < 3 * WINDOW {
            context.sleep(Duration::from_millis(100)).await;
        }

        // X: member 0's published tip, and the offer at it (Y6.1).
        let store = members[0].clone();
        let (x, offer, history) = {
            let slot = store.read().await;
            let member = slot.as_ref().expect("member 0");
            let (x, offer) = member.sync_offer().await.expect("the offer");
            let history = (member.history().root().expect("history root"), member.history().leaves());
            (x, offer, history)
        };
        assert_eq!(sim.header_at(1, x.height).await, Some(x));
        let b = retention(x.height + 1 - WINDOW, x.height, Kept::for_tests(4)).b;
        let l = Layout {
            prefix: "sync".into(),
            translator: EightCap,
            strategy: Sequential,
        };

        // Killed mid-state-sync: a peer with one-operation batches is still serving.
        let short = peer(&context, &store, offer.clone(), 1);
        let served = short.source.ops.clone();
        let task = context.child("attempt_1").spawn({
            let l = l.clone();
            move |context| async move {
                let mut handover = Handover::begin(context.child("handover"), &l, x, b, Kept::for_tests(4))
                    .await
                    .expect("begin");
                drop(handover.sync_state(short).await);
                unreachable!("the state sync ended before the kill");
            }
        });
        wait(&context, Duration::from_secs(60), "state sync progress", || {
            served.load(Ordering::Relaxed) >= 32
        })
        .await;
        task.abort();
        drop(task.await);
        let total = offer.range.end - offer.range.start;
        assert!(served.load(Ordering::Relaxed) < total, "the state sync finished first");

        // The chain moves on; an offer at a later tip is another height's.
        let later = members[1].clone();
        context.sleep(Duration::from_secs(2)).await;
        let (y, other) = later.read().await.as_ref().expect("member 1").sync_offer().await.expect("the offer");
        assert!(y.height > x.height);

        // Resumed: faulty peers are refused, and a short-batch peer completes the sync. Killed
        // mid-backfill.
        let progress = Arc::new(Mutex::new(Progress::default()));
        let honest = peer(&context, &store, offer.clone(), 7);
        let refetched = honest.source.ops.clone();
        let task = context.child("attempt_2").spawn({
            let (l, store, other, offer, progress) =
                (l.clone(), store.clone(), other.clone(), offer.clone(), progress.clone());
            move |context| async move {
                let mut handover = Handover::begin(context.child("handover"), &l, x, b, Kept::for_tests(4))
                    .await
                    .expect("resume");
                // Each faulty offer is refused (D-1: the caller asks for another), then the
                // honest one completes the sync.
                let expected = [
                    Reject::RootNotInHeader,
                    Reject::BadWitness,
                    Reject::BadRange,
                    Reject::LastCommit("the proof does not verify against o"),
                ];
                for (bad, why) in faulty(&context, &store, &offer, &other).into_iter().zip(expected) {
                    match handover.sync_state(bad).await {
                        Err(SyncError::Refused(reject)) => assert_eq!(reject, why),
                        other => unreachable!("refused: {other:?}"),
                    }
                }
                handover.sync_state(honest).await.expect("the state sync");
                drop(backfill(&context, handover, &store, b, &progress).await);
                unreachable!("the backfill ended before the kill");
            }
        });
        wait(&context, Duration::from_secs(120), "backfill progress", || {
            progress.lock().responses >= 2
        })
        .await;
        task.abort();
        drop(task.await);
        let lowest = progress.lock().lowest.expect("a held run");
        assert!(lowest > b + 1, "the backfill finished first");
        // The killed sync's journal was within one undurable CW section, which Y1.5 lets CW
        // lose: after the first kill, the honest peer serves at most the range once more, its
        // last commit and, when s > 0, the boundary operation.
        let refetched = refetched.load(Ordering::Relaxed);
        assert!(refetched <= total + 2, "{refetched} operations fetched for a range of {total}");

        // Resumed again: the state is reused, the held run too; a broken header chain and wrong
        // pins are refused.
        let mut handover = Handover::begin(context.child("attempt_3"), &l, x, b, Kept::for_tests(4))
            .await
            .expect("resume");
        let honest = peer(&context, &store, offer.clone(), 0);
        let fetched = honest.source.ops.clone();
        handover.sync_state(honest).await.expect("state");
        // The completed state sync is reused whole: only its last commit is fetched again.
        let fetched = fetched.load(Ordering::Relaxed);
        assert!(fetched <= 1, "{fetched} operations fetched for a synced state");
        let next = lowest - 1;
        assert_eq!(handover.next(), Some(next), "the held run was not reused");
        // The right block at `next`, then one at the right height whose digest is not the one
        // its child names.
        let mut broken = response(&store, next, b).await;
        broken[1].header[56] ^= 1;
        handover = match handover.backfill(broken).await.expect("backfill") {
            Backfilled::Refused(handover, reject) => {
                assert_eq!(reject, BackfillReject::Chain { height: next - 1 });
                handover
            }
            Backfilled::Accepted(_) => unreachable!("a broken header chain was accepted"),
        };
        assert_eq!(handover.next(), Some(next), "a refused response moved the backfill");
        let progress = Mutex::new(Progress::default());
        let handover = backfill(&context, handover, &store, b, &progress).await;
        let pins = store.read().await.as_ref().expect("member 0").history().pins(b).await;
        let pins = pins.expect("pins at b");
        let mut wrong = pins.clone();
        wrong[0] = Digest::from([0xAB; 32]);
        // X's finalization: this scenario's chain has no consensus, so a stand-in naming X.
        let x_final = kestrel_execution::store::testing::finalization(&x.digest);
        let handover = match handover.finish(wrong, x_final.clone()).await.expect("finish") {
            Finished::Refused(handover, reject) => {
                assert_eq!(reject, SyncReject::Root);
                handover
            }
            Finished::Open(_) => unreachable!("wrong pins were accepted"),
        };
        let Finished::Open(synced) = handover.finish(pins, x_final).await.expect("finish") else {
            unreachable!("honest pins were refused");
        };

        // The store is X's: its tip, state root and history (X's leaf included) are member 0's
        // at X, and it holds every member's blocks b … X and nothing below b.
        assert_eq!(synced.published().tip().header, x);
        assert_eq!(scheme1(&synced.state().root()), x.state_root);
        let synced_history = (synced.history().root().expect("history root"), synced.history().leaves());
        assert_eq!(synced_history, history);
        assert_eq!(synced.retained_from(), Some(b));
        let mut oldest = None;
        for height in b..=x.height {
            let held = synced.retained(height).await.expect("archive").expect("held");
            for (i, member) in members.iter().enumerate() {
                let theirs = response(member, height, height).await.remove(0);
                assert_eq!(held, theirs, "block {height}, member {i}");
            }
            if oldest.is_none() && !held.receipts.is_empty() {
                oldest = Some((height, held.receipts[0]));
            }
        }

        // It serves a kind-1 proof of its oldest retained receipt, and a tip state proof, that
        // the wallet verifies.
        let published = synced.published();
        let shared: kestrel_node::proofs::Shared<deterministic::Context, EightCap, Sequential> =
            Arc::new(AsyncRwLock::new(Some(synced)));
        let (service, ingress) = Service::new(context.child("proofs"), shared, published);
        let _service = context.child("service").spawn(|_| service.run());
        let (height, receipt) = oldest.expect("a receipt in b … X");
        let reply = ingress
            .admit(Query::Receipt { height, index: 0 }, b)
            .expect("admitted")
            .await
            .expect("a reply");
        let Reply::Proof { anchor, proof } = reply else {
            unreachable!("no receipt proof: {reply:?}");
        };
        let anchor = Header::decode(&anchor).expect("the anchor");
        assert_eq!(anchor, x);
        let proof = ReceiptProof::decode(&proof).expect("a receipt proof");
        assert!(matches!(proof.anchor, Anchor::History { .. }), "kind 1");
        let verified = proof.verify(&anchor, height, 0).expect("the wallet's check");
        assert_eq!(verified.receipt, receipt);
        let account = Key::new(*sim.wallets.addresses[0].hash());
        let reply = ingress
            .admit(Query::State { account: account.clone() }, b)
            .expect("admitted")
            .await
            .expect("a reply");
        let Reply::Proof { anchor, proof } = reply else {
            unreachable!("no state proof: {reply:?}");
        };
        let anchor = Header::decode(&anchor).expect("the anchor");
        assert_eq!(anchor, x);
        let value = StateProof::decode(&proof)
            .expect("a state proof")
            .verify(&anchor.state_root, &account)
            .expect("the wallet's check");
        assert!(value.is_some());

        println!(
            "T13: synced to X = {} from b = {b}, killed twice, faulty peers refused, proofs verified",
            x.height
        );
        sim.check().await;
    });
}
