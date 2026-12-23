//! Decision 0034's addendum: an upper bound on how deep a rebuild can get. n = 7; after minute
//! 1 a test filter drops every finalize vote at every member, so views advance on certified
//! notarizations but nothing finalizes. That is the worst case for depth: a partition that
//! stops finalization stops notarization too. At the stall's end it counts the views any member
//! certified above a member's last finalized one. That bounds the blocks a rebuild there would
//! execute again (execution AP5) if its committed block stayed at that finalization: a block
//! is proposed only on a parent its leader certified. It is a bound, not a measured rebuild:
//! this harness's application has no store, and the store's `rebuild_depth_max` gauge gives the
//! real depth once certification is wired (M1 PR 2d). It also records, on Linux, the process's
//! resident memory over the healthy minute and its peak over the stall alone (all seven members
//! and the deterministic runtime's in-memory storage). The store's side, the heap a rebuild
//! holds, is `kestrel-execution`'s `rebuild_memory`. After the filter lifts, finalization
//! resumes.

use std::collections::BTreeSet;
use std::time::Duration;

use commonware_consensus::simplex::types::Vote;
use commonware_consensus::types::View;
use commonware_runtime::{Clock as _, Runner as _};

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::network::Home;

/// Resident memory now and at its peak since the last reset, in MiB; zero off Linux.
fn resident() -> (u64, u64) {
    if cfg!(target_os = "linux") {
        crate::measure::million::resident()
    } else {
        (0, 0)
    }
}

/// Returns the depth bound at the stall's end.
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
        if cfg!(target_os = "linux") {
            crate::measure::million::reset_peak();
        }
        sim.context.sleep(Duration::from_secs(2)).await;
        let frozen: Vec<View> = all.iter().map(|&i| sim.last_finalized(i)).collect();
        sim.context.sleep(Duration::from_secs(minutes * 60)).await;
        let (stalled, most) = resident();
        let now: Vec<View> = all.iter().map(|&i| sim.last_finalized(i)).collect();
        assert_eq!(now, frozen, "finalized while finalize votes were dropped");

        // Views certified by any member; each member's bound counts those above its own
        // last finalized view.
        let certified: BTreeSet<View> = all
            .iter()
            .flat_map(|&i| {
                sim.reporter(i)
                    .certifications
                    .lock()
                    .keys()
                    .copied()
                    .collect::<Vec<_>>()
            })
            .collect();
        let bound = frozen
            .iter()
            .map(|finalized| certified.range(finalized.next()..).count())
            .max()
            .unwrap_or(0);
        eprintln!(
            "m1_rebuild_depth: {minutes} min without finalization: at most {bound} blocks above \
             a member's last finalization; resident memory {started} MiB at start, {healthy} MiB \
             after the healthy minute, {stalled} MiB at the end of the stall (peak over the \
             stall {most} MiB)"
        );
        assert!(bound > 0, "no view was certified during the stall");

        // The filter lifts: finalization resumes.
        for inbound in &sim.inbound {
            inbound.pass_votes();
        }
        let resumed = frozen.iter().max().copied().unwrap_or(View::zero()).next();
        sim.finalized(&all, resumed).await;
        sim.check(&[]);
        bound
    })
}

#[test]
fn m1_rebuild_depth() {
    rebuild_depth(181, 3);
}

/// The depth bound over 30 minutes, as long as T17's stall. Run by hand, not nightly: it peaks
/// at about 15.2 GiB, and its memory grows with the stall (F6: Simplex keeps every view above the last finalization, and the simulation keeps
/// the members' disks and every certificate in RAM).
#[test]
#[ignore = "long simulation: by hand, about 15.2 GiB (docs/STATUS.md)"]
fn m1_rebuild_depth_thirty_minutes() {
    rebuild_depth(182, 30);
}
