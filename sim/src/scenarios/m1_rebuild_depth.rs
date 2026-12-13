//! Decision 0034's addendum: how deep a rebuild can get. n = 7; after minute 1 a test filter
//! drops every finalize vote at every member, so views advance on certified notarizations but
//! nothing finalizes. That is the worst case for depth: a partition that stops finalization
//! stops notarization too. Every second, at every member, it counts the certified views above
//! that member's last finalized one: at most the blocks a rebuild there would execute again
//! (execution AP5), one per view. Each of them must be notarized, which is why the depth is
//! set by quorum notarizations and not by faulty input. It records the peak depth and, on
//! Linux, the process's resident memory over the healthy minute and over the stall (all seven
//! members and the deterministic runtime's in-memory storage). The store's side, the heap a
//! rebuild holds per block, is `kestrel-execution`'s `rebuild_memory_grows_with_depth`. After
//! the filter lifts, finalization resumes.

use std::time::Duration;

use commonware_consensus::simplex::types::Vote;
use commonware_consensus::types::View;
use commonware_runtime::{Clock as _, Runner as _};

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::network::Home;

/// Member `i`'s certified views above its last finalized one. Each must be notarized.
fn depth(sim: &Sim, i: usize) -> usize {
    let finalized = sim.last_finalized(i);
    let reporter = sim.reporter(i);
    let notarized = reporter.notarizations.lock();
    let above: Vec<View> = reporter
        .certified
        .lock()
        .iter()
        .copied()
        .filter(|view| *view > finalized)
        .collect();
    for view in &above {
        assert!(
            notarized.contains_key(view),
            "member {i}: view {view} certified without a notarization"
        );
    }
    above.len()
}

/// Resident memory now and at its peak, in MiB; zero off Linux.
fn resident() -> (u64, u64) {
    if cfg!(target_os = "linux") {
        crate::measure::million::resident()
    } else {
        (0, 0)
    }
}

/// Returns the peak depth.
fn rebuild_depth(seed: u64, minutes: u64) -> usize {
    runner(seed, Duration::from_secs(minutes * 60 + 600)).start(|context| async move {
        let mut sim = Sim::new(context, Validators::equal(7), Home::healthy(seed)).await;
        let all: Vec<usize> = (0..7).collect();
        sim.start_all().await;
        let (started, _) = resident();
        sim.context.sleep(Duration::from_secs(60)).await;
        let (healthy, _) = resident();
        for inbound in &sim.inbound {
            inbound.drop_votes(|_, vote| matches!(vote, Vote::Finalize(_)));
        }
        sim.context.sleep(Duration::from_secs(2)).await;
        let frozen: Vec<View> = all.iter().map(|&i| sim.last_finalized(i)).collect();

        let mut peak = 0;
        for _ in 0..minutes * 60 {
            sim.context.sleep(Duration::from_secs(1)).await;
            for &i in &all {
                peak = peak.max(depth(&sim, i));
            }
        }
        let (stalled, most) = resident();
        let now: Vec<View> = all.iter().map(|&i| sim.last_finalized(i)).collect();
        assert_eq!(now, frozen, "finalized while finalize votes were dropped");
        let notarized = all
            .iter()
            .map(|&i| {
                let finalized = frozen[i];
                let notarizations = sim.reporter(i).notarizations.lock();
                notarizations.keys().filter(|v| **v > finalized).count()
            })
            .max()
            .unwrap_or(0);
        eprintln!(
            "m1_rebuild_depth: {minutes} min without finalization: peak depth {peak} blocks, \
             {notarized} notarized views above the last finalization; resident memory \
             {started} MiB at start, {healthy} MiB after the healthy minute, {stalled} MiB at \
             the end of the stall (peak {most} MiB)"
        );
        assert!(peak > 0, "no view was certified during the stall");
        assert!(peak <= notarized, "{peak} deep, {notarized} notarized");

        // The filter lifts: finalization resumes.
        for inbound in &sim.inbound {
            inbound.pass_votes();
        }
        let resumed = frozen.iter().max().copied().unwrap_or(View::zero()).next();
        sim.finalized(&all, resumed).await;
        sim.check(&[]);
        peak
    })
}

#[test]
fn m1_rebuild_depth() {
    rebuild_depth(181, 3);
}

/// T17's 30 minutes (nightly).
#[test]
#[ignore = "long simulation: nightly"]
fn m1_rebuild_depth_thirty_minutes() {
    rebuild_depth(182, 30);
}
