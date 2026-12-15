//! Catch-up on the real node (storage G5; execution AP3, BV2, V2; PR 6 requirement 5). n = 7,
//! idle, on LAN links (`Home::lan`): views take a few ms, so each leader waits out BP1's 50 ms
//! and blocks land exactly 50 ms apart. V2's 10 minutes then span 12,000 heights.
//!
//! - **Genesis delivery:** every member, started fresh, is delivered genesis by marshal and goes
//!   on to commit.
//! - **V2's height edge, before and after a restart.** At member 1's committed tip, a block one
//!   height up, 50 ms after the tip, names in its one transfer the ancestor 11,999 or 12,000
//!   heights below it: 599,950 ms or 600,000 ms before it. The leader's build includes the first
//!   and certifies the block; it leaves the second out; and a block carrying the second is
//!   refused at certification as `Recent`, not as corruption: the store's index reaches the
//!   12,000th header. The same checks run on member 1's store reopened after a kill, whose index
//!   is rebuilt from the retained archive.
//! - **A kill between `deliver` and the acknowledgement,** with a day-old clock. Member 2 commits
//!   a block and never acknowledges it (`Probe::hold`), is killed, and restarts with its clock a
//!   day ahead, so every block is a day old to it. Bar: marshal delivers the held block again,
//!   member 2 catches up, certifies a block built after its restart and reports its
//!   finalization: BV2 has no lower bound (decision 0050).
//!
//! The run takes about ten minutes of simulated time.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _, Supervisor as _};
use kestrel_execution::ledger::validity::{BlockReject, Chain, RECENT_MS, SPACING_MS};
use kestrel_execution::store::testing_chain::{context, leader};
use kestrel_execution::store::{RECENT_HEIGHTS, Reject, Store};
use kestrel_protocol::block::{Block, tx_root};
use kestrel_protocol::genesis::Genesis;
use kestrel_protocol::header::Header;

use crate::coded::node;
use crate::coded::ns::{self, Ns};
use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 7;
/// The member whose store is checked at V2's edge, before and after its restart.
const EDGE: usize = 1;
/// The member killed before acknowledging a block, restarted a day ahead.
const HELD: usize = 2;
const DAY_MS: i64 = 86_400_000;
const STEP: Duration = Duration::from_millis(100);

type MemberStore =
    Store<Ns, commonware_storage::translator::EightCap, commonware_parallel::Sequential>;

async fn wait(sim: &Coded, limit: Duration, what: &str, done: impl AsyncFn(&Coded) -> bool) {
    let mut waited = Duration::ZERO;
    while !done(sim).await {
        assert!(waited < limit, "{what}: not within {limit:?}");
        sim.context.sleep(STEP).await;
        waited += STEP;
    }
}

/// V2's edge at one store's committed tip, for a block 50 ms after it: the oldest ancestor
/// less than `RECENT_MS` before it and the newest one not, by timestamp (V2 is a time rule),
/// with how many heights below the block each is and how long before it (ms).
#[derive(Debug)]
struct Edge {
    tip: u64,
    inside_below: u64,
    inside_ms: u64,
    outside_below: u64,
    outside_ms: u64,
}

/// Runs the edge checks on `store` at its committed tip and returns it.
async fn edge(sim: &Coded, store: MemberStore, seed: u64) -> (MemberStore, Edge) {
    let chain = Chain::of(&sim.genesis).expect("the run's genesis");
    let tip = store.published().tip().header;
    let height = tip.height + 1;
    let timestamp = tip.timestamp_ms + SPACING_MS;
    let ancestor = async |at: u64| {
        let retained = store
            .retained(at)
            .await
            .expect("the archive")
            .expect("V2's window is retained");
        Header::decode(&retained.header).expect("a retained header")
    };
    // Timestamps rise along the chain (BV1), and BV1's spacing puts the first ancestor outside
    // the window at most `RECENT_HEIGHTS` below the block: search heights for the edge.
    let (mut lo, mut hi) = (height - RECENT_HEIGHTS, tip.height);
    assert!(
        timestamp - ancestor(lo).await.timestamp_ms >= RECENT_MS,
        "an ancestor {RECENT_HEIGHTS} heights below is inside V2's window"
    );
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if timestamp - ancestor(mid).await.timestamp_ms >= RECENT_MS {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (inside, outside) = (ancestor(hi).await, ancestor(lo).await);
    let found = Edge {
        tip: tip.height,
        inside_below: height - hi,
        inside_ms: timestamp - inside.timestamp_ms,
        outside_below: height - lo,
        outside_ms: timestamp - outside.timestamp_ms,
    };
    assert!(
        found.inside_ms < RECENT_MS
            && found.outside_ms >= RECENT_MS
            && found.outside_below == found.inside_below + 1,
        "not V2's edge: {found:?}"
    );
    // The spare account's first send, which carries its keys; it never commits here.
    let transfer = |recent, salt| {
        sim.wallets
            .spare_transfer(&sim.params, 0, recent, true, 0, seed ^ salt)
    };
    let (tx_in, tx_out) = (transfer(inside.digest, 1), transfer(outside.digest, 2));
    let view = 1 << 40;
    let genesis = Genesis::decode(&sim.genesis).expect("the run's genesis");
    let ctx = context(view, &leader(&genesis, view), &tip.digest);
    let build = async |store: MemberStore, tx| {
        let (store, built) = store
            .build(&chain, &tip.digest, &ctx, timestamp, [tx])
            .await
            .expect("the store");
        let bytes = built.expect("the leader's block certifies");
        (store, Block::decode(&bytes).expect("a block"))
    };

    // The leader leaves the transfer 12,000 heights out, and includes the one 11,999 below.
    let (store, left_out) = build(store, &tx_out).await;
    assert!(left_out.txs.is_empty(), "built with the 12,000th ancestor");
    let (store, built) = build(store, &tx_in).await;
    assert_eq!(built.txs, vec![tx_in], "the 11,999th ancestor left out");

    // The same block with the 12,000th ancestor named is refused at certification.
    let mut forged = built;
    forged.txs = vec![tx_out];
    forged.header.tx_root = tx_root(&forged.txs);
    let bytes = forged.encode().expect("a block");
    let (store, verdict) = store.certify(&chain, &bytes, &[]).await.expect("the store");
    assert!(
        matches!(
            verdict,
            Err(Reject::Invalid(BlockReject::Recent { index: 0 }))
        ),
        "the 12,000th ancestor: {verdict:?}"
    );
    (store, found)
}

/// The edge checks on running member `i`'s store, under its write lock.
async fn edge_live(sim: &Coded, i: usize, seed: u64) -> Edge {
    let shared = sim.store(i).expect("the member runs").shared();
    let mut slot = shared.write().await;
    let store = slot.take().expect("the member's store");
    let (store, found) = edge(sim, store, seed).await;
    *slot = Some(store);
    found
}

fn catch_up(seed: u64) {
    runner(seed, Duration::from_secs(1_800)).start(|context| async move {
        let load = Load {
            spare: true,
            ..Load::IDLE
        };
        let mut sim = Coded::new(context, Validators::equal(N), Home::lan(seed), load).await;
        sim.start_all().await;

        // Genesis delivery.
        wait(
            &sim,
            Duration::from_secs(10),
            "first commits",
            async |sim| (0..N).all(|i| sim.tip(i).is_some_and(|t| t.height > 1)),
        )
        .await;
        for i in 0..N {
            assert!(
                sim.meter.delivered_at(i, &sim.genesis_digest).is_some(),
                "member {i} was not delivered genesis"
            );
        }

        // V2's edge: 12,000 heights, at 50 ms, are 10 minutes.
        let started = ms(sim.context.current());
        wait(
            &sim,
            Duration::from_secs(900),
            "12,000 heights",
            async |sim| {
                // Every leader's build walks V2's whole window: a member that stops here could
                // not read it, and its nullified views would space the window out.
                for (i, node) in sim.nodes.iter().enumerate() {
                    let stopped = node.as_ref().and_then(|n| n.stopped());
                    assert!(stopped.is_none(), "member {i} stopped: {stopped:?}");
                }
                sim.tip(EDGE)
                    .is_some_and(|t| t.height > RECENT_HEIGHTS + 10)
            },
        )
        .await;
        let reached = ms(sim.context.current()) - started;
        // The runtime's event digest: the same build and seed must give the same run.
        let audit_reached = sim.context.auditor().state();
        let before = edge_live(&sim, EDGE, seed).await;

        // After a restart: the store reopened from disk, its index rebuilt from the archive.
        sim.kill(EDGE).await;
        let reopened = Store::open(
            Ns::new(sim.context.child("reopen"), ns::prefix(EDGE)),
            &node::layout(),
        )
        .await
        .expect("the member's store reopens");
        let (reopened, after) = edge(&sim, reopened, seed).await;
        drop(reopened);
        sim.start(EDGE).await;

        // A kill between `deliver` and the acknowledgement, then a restart a day ahead.
        let at = sim.tip(HELD).expect("member 2 runs").height + 20;
        sim.probe.hold(Some((HELD, at)));
        wait(
            &sim,
            Duration::from_secs(30),
            "held acknowledgement",
            async |sim| sim.probe.held(),
        )
        .await;
        assert_eq!(sim.tip(HELD).map(|t| t.height), Some(at));
        sim.kill(HELD).await;
        sim.probe.hold(None);
        sim.members[HELD]
            .skew
            .store(DAY_MS, std::sync::atomic::Ordering::Relaxed);
        let restarted = ms(sim.context.current());
        sim.start(HELD).await;
        wait(
            &sim,
            Duration::from_secs(60),
            "day-ahead member finalizes",
            async |sim| {
                let built = sim.meter.built_between(restarted, u64::MAX);
                built
                    .iter()
                    .any(|(block, _)| sim.meter.finalized_at(HELD, block).is_some())
                    && sim
                        .probe
                        .certified(HELD)
                        .iter()
                        .any(|(_, block, _)| built.iter().any(|(d, _)| d == block))
            },
        )
        .await;
        let redelivered = sim.probe.redelivered(HELD);
        assert!(
            redelivered.contains(&at),
            "the unacknowledged block {at} was not delivered again: {redelivered:?}"
        );

        // Blocks finalize every 50 ms: stop finality so that every finalized block is
        // delivered, and its parent known to the checks, before they run.
        sim.context.sleep(Duration::from_secs(5)).await;
        sim.votes.drop_finalizes(true);
        sim.context.sleep(Duration::from_secs(1)).await;
        sim.check().await;
        let tips = sim.agreed_tips().await;
        println!(
            "m1_catch_up: 12,000 heights in {reached} ms; V2's edge before the restart at \
             height {} {before:?}, after it at {} {after:?}; member {HELD} redelivered {at} and \
             finalized a day ahead; tips {tips:?}; audit at 12,000 heights {audit_reached}, at \
             the end {}",
            before.tip,
            after.tip,
            sim.context.auditor().state()
        );
    });
}

/// Genesis delivery, V2's 12,000-height edge before and after a restart, and a member killed
/// before its acknowledgement catching up with its clock a day ahead.
#[test]
#[ignore = "long simulation: nightly (about 25 minutes)"]
fn m1_catch_up() {
    catch_up(0xca);
}
