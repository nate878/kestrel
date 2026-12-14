//! A member restarted more than 10 s into a finality stall leaves the view it replays to (the
//! BV2 hang, STATUS). n = 7, idle, paying decision 0042's costs. After 20 healthy seconds every
//! finalize vote is dropped, so views advance on certified notarizations and nothing finalizes.
//! 10 s into the stall member 6 is killed and restarted 10 s later, so the block of the view it
//! replays to is more than 10 s old. It must certify that view, through marshal's
//! `verify_notarized` (Patch 8), which skips BV2's window, and vote in a later view within
//! `LEAVE` of its restart. The run then reports its pace through the stall against member 0's,
//! lifts the stall and checks every member.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::probe::Costs;
use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 7;
const RESTARTED: usize = 6;
const STEP: Duration = Duration::from_millis(100);
/// How long after its restart the member may take to vote in a view above its replayed one: it
/// first executes the path above its committed block again (AP5).
const LEAVE: Duration = Duration::from_secs(10);
/// How long the run follows the member through the stall after its restart.
const FOLLOW: Duration = Duration::from_secs(30);

fn ms_of(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).expect("a short run")
}

/// Member `i`'s highest view reported notarized, if any.
fn notarized(sim: &Coded, i: usize) -> Option<u64> {
    sim.probe.notarized(i).keys().next_back().copied()
}

/// Member `i`'s first view reported notarized at or after `since`: after a restart, the view
/// its journal replays to.
fn first_notarized(sim: &Coded, i: usize, since: u64) -> Option<u64> {
    sim.probe
        .notarized(i)
        .into_iter()
        .filter(|&(_, at)| at >= since)
        .min_by_key(|&(_, at)| at)
        .map(|(view, _)| view)
}

/// Member `i`'s first vote, of any kind, in a view above `view` at or after `since`: (view, ms).
fn voted_above(sim: &Coded, i: usize, view: u64, since: u64) -> Option<(u64, u64)> {
    sim.votes
        .sent_by(i)
        .into_iter()
        .filter(|((v, _), (_, at))| *v > view && *at >= since)
        .map(|((v, _), (_, at))| (v, at))
        .min_by_key(|&(_, at)| at)
}

/// Member `i`'s highest view voted in.
fn highest_voted(sim: &Coded, i: usize) -> u64 {
    sim.votes
        .sent_by(i)
        .into_iter()
        .map(|((v, _), _)| v)
        .max()
        .unwrap_or(0)
}

fn stall_restart(seed: u64) {
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::IDLE,
        )
        .await;
        sim.charge(Costs::MEASURED);
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(20)).await;
        sim.votes.drop_finalizes(true);
        sim.context.sleep(Duration::from_secs(2)).await;
        let frozen = sim.agreed_tips().await;
        sim.context.sleep(Duration::from_secs(8)).await;
        sim.kill(RESTARTED).await;
        sim.context.sleep(Duration::from_secs(10)).await;
        let restarted = ms(sim.context.current());
        let others_at = notarized(&sim, 0).expect("member 0 notarized views");
        sim.start(RESTARTED).await;

        // It leaves the view it replays to.
        let (replayed, left) = loop {
            let replayed = first_notarized(&sim, RESTARTED, restarted);
            if let Some(replayed) = replayed
                && let Some(left) = voted_above(&sim, RESTARTED, replayed, restarted)
            {
                break (replayed, left);
            }
            assert!(
                ms(sim.context.current()) - restarted < ms_of(LEAVE),
                "member {RESTARTED} voted in no view above the one it replayed to \
                 ({replayed:?}) within {LEAVE:?} of its restart; tip {:?}",
                sim.tip(RESTARTED).map(|t| t.height),
            );
            sim.context.sleep(STEP).await;
        };

        // Its pace through the rest of the stall, against member 0's.
        let follow_end = restarted + ms_of(FOLLOW);
        sim.context
            .sleep(Duration::from_millis(
                follow_end.saturating_sub(ms(sim.context.current())),
            ))
            .await;
        let (own, others) = (
            highest_voted(&sim, RESTARTED),
            notarized(&sim, 0).unwrap_or(0),
        );
        assert_eq!(
            sim.agreed_tips().await[..RESTARTED],
            frozen[..RESTARTED],
            "finalized during the stall"
        );
        println!(
            "m1_stall_restart: member {RESTARTED} replayed to view {replayed} and voted in view \
             {} {} ms after its restart; {} s after it, it had voted up to view {own} and member \
             0 had notarized up to view {others} (view {others_at} at the restart)",
            left.0,
            left.1 - restarted,
            FOLLOW.as_secs(),
        );

        sim.votes.drop_finalizes(false);
        sim.context.sleep(Duration::from_secs(30)).await;
        sim.check();
    });
}

/// A member restarted more than 10 s into a finality stall leaves the view it replays to.
#[test]
fn m1_stall_restart_leaves_its_view() {
    stall_restart(0xb2);
}
