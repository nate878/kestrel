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

/// The deepest rebuild each store reported (`rebuild_depth_max`), by the store's metric
/// prefix, from the runtime's metrics.
fn rebuild_depths(sim: &Coded) -> Vec<String> {
    sim.context
        .encode()
        .lines()
        .filter(|l| !l.starts_with('#') && l.contains("rebuild_depth_max"))
        .filter_map(|l| {
            let (name, value) = l.rsplit_once(' ')?;
            let store = name.split("_rebuild_depth_max").next()?;
            (value != "0").then(|| format!("{store} {value}"))
        })
        .collect()
}

/// One run: a stall of `minutes`, with `RESTARTED` killed one minute in and restarted 10 s
/// later.
fn stall_recover(seed: u64, minutes: u64) {
    runner(seed, Duration::from_secs(minutes * 60 + 600)).start(|context| async move {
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
        let depth = oracle.highest_built().await - frozen;

        sim.votes.drop_finalizes(false);
        let lifted = sim.context.current();
        while oracle.height().await == frozen {
            assert!(
                sim.context.current().duration_since(lifted).unwrap() < Duration::from_secs(60),
                "no finalization within 60 s of the lift"
            );
            sim.context.sleep(STEP).await;
        }
        let resumed = sim.context.current().duration_since(lifted).unwrap();
        let target = oracle.highest_built().await.min(frozen + depth);
        let mut waited = Duration::ZERO;
        while tips(&sim).await.iter().any(|&h| h < target) {
            assert!(waited < Duration::from_secs(120), "members short of {target}");
            sim.context.sleep(STEP).await;
            waited += STEP;
        }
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
             {minutes}-minute stall; stores that rebuilt (deepest rebuild) {:?} at {} ms a block; first finalization {} ms \
             after the lift; every member at height {target} or above with the reference's \
             headers; resident memory {started} MiB at start, {healthy} MiB after the healthy \
             minute, {stalled} MiB at the stall's end (peak {peak}), {ended} MiB after recovery",
            rebuild_depths(&sim),
            EXEC_COST.as_millis(),
            resumed.as_millis(),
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
