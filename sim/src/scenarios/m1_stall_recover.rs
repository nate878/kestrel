//! F6's stall-and-recover run (M1 PR 2d3; decision 0037). n = 7 on the coded stack, every
//! member certifying through its own store (G1) and paying `EXEC_COST` of simulated time per
//! block its store executes (`coded/certify.rs`). After a healthy minute, every finalize vote is
//! dropped for a few minutes (2 in the suite, 5 nightly), so views advance on certified notarizations and nothing finalizes.
//! One minute into the stall, member 6 is killed and restarted 10 s later: its cache is lost, so
//! its first certification executes the whole path above its committed block again. When the
//! filter lifts, finalization resumes and every member executes to the reference's headers.
//! It reports the stall's depth, each store's deepest rebuild, the time from the lift to the
//! first new finalization, and the process's resident memory through the run.

use std::time::Duration;

use commonware_runtime::{Clock as _, Metrics as _, Runner as _};
use kestrel_execution::store::Reject;

use crate::coded::app::Load;
use crate::coded::certify::EXEC_COST;
use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::network::Home;

const N: usize = 7;
const RESTARTED: usize = 6;
const STEP: Duration = Duration::from_millis(100);

/// Resident memory now and at its peak since the last reset, in MiB; zero off Linux.
fn resident() -> (u64, u64) {
    if cfg!(target_os = "linux") {
        crate::measure::million::resident()
    } else {
        (0, 0)
    }
}

/// Every member's tip, checked against the reference's header at its height.
async fn tips(sim: &Coded) -> Vec<u64> {
    let execution = sim.execution.as_ref().expect("execution enabled");
    let mut out = Vec::new();
    for (i, member) in execution.members.iter().enumerate() {
        let tip = member.tip().expect("store open");
        let reference = execution.oracle.header_at(tip.height).await;
        assert_eq!(reference, Some(tip), "member {i} at height {}", tip.height);
        out.push(tip.height);
    }
    out
}

/// Every store's `rebuild_depth_max` sample, labels included: the most ancestors one
/// certification executed again (the certified block not counted).
fn rebuild_depths(sim: &Coded) -> Vec<String> {
    sim.context
        .encode()
        .lines()
        .filter(|l| !l.starts_with('#') && l.contains("rebuild_depth_max"))
        .map(str::to_owned)
        .collect()
}

/// One run: a stall of `minutes`, with `RESTARTED` killed one minute in and restarted 10 s
/// later.
fn stall_recover(seed: u64, minutes: u64) {
    runner(seed, Duration::from_secs(minutes * 60 + 900)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::LOADED,
        )
        .await;
        sim.execute_certifying(EXEC_COST).await;
        sim.start_all().await;
        let (started, _) = resident();
        sim.context.sleep(Duration::from_secs(60)).await;
        let (healthy, _) = resident();
        let execution = sim.execution.as_ref().unwrap();
        let oracle = execution.oracle.clone();
        let members = execution.members.clone();
        assert!(oracle.height().await > 0, "nothing finalized while healthy");

        sim.votes.drop_finalizes(true);
        if cfg!(target_os = "linux") {
            crate::measure::million::reset_peak();
        }
        sim.context.sleep(Duration::from_secs(2)).await;
        let frozen = oracle.height().await;
        sim.context.sleep(Duration::from_secs(58)).await;
        sim.kill(RESTARTED).await;
        sim.context.sleep(Duration::from_secs(10)).await;
        sim.start(RESTARTED).await;
        sim.context
            .sleep(Duration::from_secs(minutes * 60 - 70))
            .await;
        let (stalled, peak) = resident();
        assert_eq!(oracle.height().await, frozen, "finalized during the stall");
        let stall_tip = oracle.highest_built().await;
        let depth = stall_tip - frozen;
        assert!(depth > 0, "no block certified during the stall");

        sim.votes.drop_finalizes(false);
        let lifted = sim.context.current();
        while oracle.height().await == frozen {
            assert!(
                sim.context.current().duration_since(lifted).unwrap() < Duration::from_secs(60),
                "no finalization within 60 s of the lift"
            );
            sim.context.sleep(STEP).await;
        }
        // Sampled every 100 ms: the first block a member committed after the lift.
        let resumed = sim.context.current().duration_since(lifted).unwrap();
        // The members that stayed up commit the stall's last block within 60 s of the lift. The
        // restarted one catches up through CW's consensus and marshal, as it would with no store
        // certification (measured): within 5 minutes. Each tip's header equals the reference's,
        // and headers chain by parent digest, so so does each chain.
        let mut stayed_up = None;
        loop {
            let at = tips(&sim).await;
            let since = sim.context.current().duration_since(lifted).unwrap();
            let up = at
                .iter()
                .enumerate()
                .all(|(i, &h)| i == RESTARTED || h >= stall_tip);
            if up && stayed_up.is_none() {
                stayed_up = Some(since);
            }
            if up && at[RESTARTED] >= stall_tip {
                break;
            }
            assert!(
                up || since < Duration::from_secs(60),
                "members short of {stall_tip} 60 s after the lift: tips {at:?}"
            );
            assert!(
                since < Duration::from_secs(300),
                "the restarted member short of {stall_tip} 5 minutes after the lift: tips {at:?}"
            );
            sim.context.sleep(STEP).await;
        }
        let stayed_up = stayed_up.expect("set before the loop ends");
        let caught_up = sim.context.current().duration_since(lifted).unwrap();
        for (i, member) in members.iter().enumerate() {
            let refusals = member.refusals.lock();
            assert!(
                refusals.iter().all(|r| matches!(r, Reject::ForeignBranch)),
                "member {i} refused a block: {refusals:?}"
            );
        }
        let (ended, _) = resident();
        println!(
            "m1_stall_recover: {depth} blocks certified above height {frozen} in the \
             {minutes}-minute stall; ancestors executed again, deepest per store {:?}, at {} ms \
             a block; a member's first commit {} ms after the lift; the members that stayed up \
             at height {stall_tip} with the reference's headers {} ms after it, and the \
             restarted one {} ms after it; the process's resident \
             memory (VmRSS, VmHWM) {started} MiB at start, {healthy} MiB after the healthy \
             minute, {stalled} MiB at the stall's end (peak {peak}), {ended} MiB after recovery",
            rebuild_depths(&sim),
            EXEC_COST.as_millis(),
            resumed.as_millis(),
            stayed_up.as_millis(),
            caught_up.as_millis(),
        );
        sim.check();
    });
}

#[test]
fn m1_stall_recover() {
    stall_recover(0x2d3, 2);
}

/// Five minutes (nightly).
#[test]
#[ignore = "long simulation: nightly"]
fn m1_stall_recover_five_minutes() {
    stall_recover(0x2d4, 5);
}
