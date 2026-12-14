//! A member restarted more than 10 s into a finality stall leaves the view it replays to (the
//! BV2 hang, STATUS). n = 7, idle, paying decision 0042's costs. After 20 healthy seconds every
//! finalize vote is dropped, so views advance on certified notarizations and nothing finalizes.
//! 10 s into the stall member 6 is killed and restarted 10 s later. Within `LEAVE` of its restart
//! it must report a live certification (`certified_live`) of a block built more than 10 s before
//! the restart. That takes marshal's `verify_notarized` (Patch 8), which skips BV2's window:
//! without it the run fails at seed `0xb2`. It must then vote in a later view. The run reports its pace through the
//! stall against member 0's, lifts the stall and checks every member.

use std::collections::BTreeMap;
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
/// How long after its restart the member may take to certify a view whose block is over 10 s old:
/// it first executes the path above its committed block again (AP5).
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

/// BV2's lower bound (ms): a fresh proposal's block further behind the clock waits forever.
const BEHIND_MS: u64 = 10_000;

/// Member `i`'s first live certification after its restart at `restarted`: a report of a view
/// above `above`, of a block (by digest) built more than `BEHIND_MS` before the restart, with
/// its store having executed blocks between the restart and the report. A certification its
/// journal replays executes nothing itself; marshal's delivery could execute in the same span, so
/// this is not proof on its own: the run fails at seed `0xb2` without Patch 8 (Codex #94 round
/// 3). (view, when, the block's age then).
fn certified_live(sim: &Coded, i: usize, above: u64, restarted: u64) -> Option<(u64, u64, u64)> {
    let built: BTreeMap<_, u64> = sim
        .meter
        .built_between(0, u64::MAX)
        .into_iter()
        .map(|(digest, b)| (digest, b.at))
        .collect();
    let executed = sim.probe.executed(i);
    sim.probe
        .certified(i)
        .into_iter()
        .filter(|&(view, _, at)| at >= restarted && view > above)
        .find_map(|(view, block, at)| {
            let built_at = *built.get(&block)?;
            let old = built_at + BEHIND_MS < restarted;
            let live = executed.iter().any(|&e| e >= restarted && e <= at);
            (old && live).then_some((view, at, at - built_at))
        })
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
        let own_certified = sim
            .probe
            .certified(RESTARTED)
            .into_iter()
            .map(|(view, _, _)| view)
            .max()
            .unwrap_or(0);
        sim.kill(RESTARTED).await;
        sim.context.sleep(Duration::from_secs(10)).await;
        let restarted = ms(sim.context.current());
        let others_at = notarized(&sim, 0).expect("member 0 notarized views");
        sim.start(RESTARTED).await;

        // It certifies a view whose block is over 10 s old, within `LEAVE`.
        let (replayed, certified_at, age) = loop {
            let found = certified_live(&sim, RESTARTED, own_certified, restarted);
            if let Some(found) = found
                && found.1 - restarted <= ms_of(LEAVE)
            {
                break found;
            }
            assert!(
                found.is_none() && ms(sim.context.current()) - restarted < ms_of(LEAVE),
                "member {RESTARTED} reported no live certification above view {own_certified} of \
                 a block over 10 s old within {LEAVE:?} of its restart (first: {found:?}); tip {:?}",
                sim.tip(RESTARTED).map(|t| t.height),
            );
            sim.context.sleep(STEP).await;
        };
        // Then, after that certification, it votes in a later view.
        let left = loop {
            if let Some(left) = voted_above(&sim, RESTARTED, replayed, certified_at) {
                break left;
            }
            assert!(
                ms(sim.context.current()) - restarted < ms_of(LEAVE) + 5_000,
                "member {RESTARTED} voted in no view above {replayed}"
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
            "m1_stall_restart: member {RESTARTED} certified view {replayed} (its block {age} ms \
             old) {} ms after its restart and voted in view {} {} ms after it; {} s after it, it \
             had voted up to view {own} and member 0 had notarized up to view {others} (view \
             {others_at} at the restart)",
            certified_at - restarted,
            left.0,
            left.1 - restarted,
            FOLLOW.as_secs(),
        );

        sim.votes.drop_finalizes(false);
        sim.context.sleep(Duration::from_secs(30)).await;
        sim.check();
    });
}

/// A member restarted more than 10 s into a finality stall certifies a view whose block is over
/// 10 s old, then leaves it.
#[test]
fn m1_stall_restart_leaves_its_view() {
    stall_restart(0xb2);
}
