//! A restart with an empty cache, and a member far behind (execution AP5). n = 7, idle, on LAN
//! links (`Home::lan`: blocks 50 ms apart), so a stall's notarized path and a 1,000-height lag
//! build up in seconds.
//!
//! - **A certified parent with an empty cache.** Every finalize vote is dropped, so views advance
//!   on certified notarizations and nothing finalizes or commits. Member 6 is killed 3 s into the
//!   stall and restarted 2 s later: its cache is empty, and the blocks it certified before the
//!   kill are in its voter's journal only. Bar: within `LEAVE` of its restart it reports a
//!   certification, and its store has executed again, in one request, the ancestry from its
//!   committed block (the rebuild). Then the stall lifts and finality resumes.
//! - **1,000 heights behind.** Member 5 is killed until the others have committed 1,000 heights
//!   past it, then restarted. Bar: it catches up through marshal's deliveries, one block a
//!   request: no request of its store executes more than `CATCH_UP_GAP` + 1 blocks, since while
//!   it is more than 64 heights behind its certifications wait and it walks no ancestry. It then
//!   certifies a block built after its restart.
//!
//! An evicted ancestor during a walk (the store's `Missing`, read one block more) is
//! `kestrel-node`'s unit test `ancestry_read_only_as_deep_as_needed` and the store's
//! `evicted_state_executed_again`: a run cannot time an eviction between a walk's read and its
//! certification.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};
use kestrel_node::app::CATCH_UP_GAP;

use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 7;
/// Restarted into a stall.
const EMPTY: usize = 6;
/// Restarted 1,000 heights behind.
const BEHIND: usize = 5;
const LAG: u64 = 1_000;
const LEAVE: Duration = Duration::from_secs(10);
const STEP: Duration = Duration::from_millis(100);

fn tip(sim: &Coded, i: usize) -> u64 {
    sim.tip(i).map_or(0, |t| t.height)
}

async fn wait(sim: &Coded, limit: Duration, what: &str, done: impl Fn(&Coded) -> bool) {
    let mut waited = Duration::ZERO;
    while !done(sim) {
        assert!(waited < limit, "{what}: not within {limit:?}");
        sim.context.sleep(STEP).await;
        waited += STEP;
    }
}

/// The most blocks one request of member `i`'s store executed since `since` (ms).
fn deepest(sim: &Coded, i: usize, since: u64) -> u64 {
    let executions = sim.probe.executions(i).into_iter();
    executions
        .filter(|&(at, _)| at >= since)
        .map(|(_, n)| n)
        .max()
        .unwrap_or(0)
}

/// Whether member `i` reported a certification since `since` (ms).
fn certified_since(sim: &Coded, i: usize, since: u64) -> bool {
    sim.probe.certified(i).iter().any(|&(_, _, at)| at >= since)
}

fn empty_cache(seed: u64) {
    runner(seed, Duration::from_secs(600)).start(|context| async move {
        let mut sim = Coded::new(context, Validators::equal(N), Home::lan(seed), Load::IDLE).await;
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(10)).await;

        // A certified parent with an empty cache.
        sim.votes.drop_finalizes(true);
        sim.context.sleep(Duration::from_secs(3)).await;
        let committed = tip(&sim, EMPTY);
        sim.kill(EMPTY).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        let restarted = ms(sim.context.current());
        sim.start(EMPTY).await;
        wait(&sim, LEAVE, "certification after the restart", |sim| {
            certified_since(sim, EMPTY, restarted) && deepest(sim, EMPTY, restarted) > 1
        })
        .await;
        let rebuilt = deepest(&sim, EMPTY, restarted);
        assert_eq!(
            tip(&sim, EMPTY),
            committed,
            "member {EMPTY} committed during the stall"
        );
        sim.votes.drop_finalizes(false);
        let frozen = tip(&sim, 0);
        wait(
            &sim,
            Duration::from_secs(30),
            "finality after the stall",
            |sim| tip(sim, 0) > frozen && tip(sim, EMPTY) > committed,
        )
        .await;

        // 1,000 heights behind.
        sim.kill(BEHIND).await;
        let left = tip(&sim, 0);
        wait(
            &sim,
            Duration::from_secs(120),
            "the others 1,000 ahead",
            |sim| tip(sim, 0) >= left + LAG,
        )
        .await;
        let restarted = ms(sim.context.current());
        let behind = tip(&sim, 0) - left;
        sim.start(BEHIND).await;
        wait(&sim, Duration::from_secs(120), "catch-up", |sim| {
            tip(sim, BEHIND) + 5 >= tip(sim, 0)
                && sim.probe.certified(BEHIND).iter().any(|&(_, block, at)| {
                    at >= restarted
                        && sim
                            .meter
                            .built_between(restarted, u64::MAX)
                            .iter()
                            .any(|(d, _)| *d == block)
                })
        })
        .await;
        let caught_up = ms(sim.context.current()) - restarted;
        let walked = deepest(&sim, BEHIND, restarted);
        println!(
            "m1_restart_with_empty_cache: member {EMPTY} restarted at height {committed} into \
             the stall and executed {rebuilt} blocks in one certification; member {BEHIND} \
             restarted {behind} heights behind, caught up and certified in {caught_up} ms, \
             executing at most {walked} blocks in one request"
        );
        assert!(
            walked <= CATCH_UP_GAP + 1,
            "member {BEHIND} executed {walked} blocks in one request while catching up"
        );

        // Blocks finalize every 50 ms: stop finality so that every finalized block is
        // delivered, and its parent known to the checks, before they run.
        sim.context.sleep(Duration::from_secs(5)).await;
        sim.votes.drop_finalizes(true);
        sim.context.sleep(Duration::from_secs(1)).await;
        sim.check().await;
        sim.agreed_tips().await;
    });
}

/// A member restarted into a finality stall certifies through its ancestry; a member 1,000
/// heights behind catches up through deliveries without walking.
#[test]
#[ignore = "long simulation: nightly (about 4 minutes; owner, 6f)"]
fn m1_restart_with_empty_cache() {
    empty_cache(0xe0);
}
