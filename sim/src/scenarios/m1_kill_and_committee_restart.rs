//! Kills on the real node: one member mid-run, then the whole committee (storage G4, execution
//! AP6, signer: votes durable before release). n = 7 under the loaded run's 300 transfers a
//! second, paying decision 0042's costs, so store work is in flight at each kill.
//!
//! - **One member:** member 3 is aborted at the first finalize vote it releases from 5 s on
//!   (`Coded::trip`), inside the send, and restarted `DOWN` later from its storage. Bar: it
//!   finalizes a block built after its restart within `RESUME` of it.
//! - **The whole committee:** every member is killed, one after another within a few ms, and
//!   all restart together `DOWN` later. Bars: each member's committed tip after its restart is at
//!   least its tip before the kill (G4 keeps every commit); within `RESUME` of the restart member
//!   0 commits a block built after it, and loaded blocks finalize again.
//!
//! Across both, the run's checks see every vote released before and after the kills: no member
//! votes twice in a view (its voter replays its journal), one chain, and every member ends on the
//! same headers and roots.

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
const KILLED: usize = 3;
const DOWN: Duration = Duration::from_secs(5);
const RESUME: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_millis(100);

fn tip(sim: &Coded, i: usize) -> u64 {
    sim.tip(i).map_or(0, |t| t.height)
}

/// Waits until member `i` reports the finalization of a block built since `since` (ms); returns
/// how long after `since`.
async fn finalizes_after(sim: &Coded, i: usize, since: u64, what: &str) -> u64 {
    loop {
        let built = sim.meter.built_between(since, u64::MAX);
        if built
            .iter()
            .any(|(block, _)| sim.meter.finalized_at(i, block).is_some())
        {
            return ms(sim.context.current()) - since;
        }
        assert!(
            ms(sim.context.current()) - since <= RESUME.as_millis() as u64,
            "{what}: member {i} finalized no block built within {RESUME:?}"
        );
        sim.context.sleep(STEP).await;
    }
}

fn kill_and_committee_restart(seed: u64) {
    runner(seed, Duration::from_secs(600)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::LOADED,
        )
        .await;
        sim.charge(Costs::MEASURED);
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(5)).await;
        let from = ms(sim.context.current());
        sim.meter.open(sim.context.current());

        // One member, killed inside its finalize vote's send.
        let view = sim.probe.notarized(0).keys().next_back().copied().unwrap_or(0);
        sim.trip(KILLED, commonware_consensus::types::View::new(view));
        while sim.tripped().is_none() {
            sim.context.sleep(Duration::from_millis(1)).await;
        }
        sim.kill(KILLED).await;
        let tripped = sim.tripped();
        sim.context.sleep(DOWN).await;
        let restarted = ms(sim.context.current());
        sim.start(KILLED).await;
        let one = finalizes_after(&sim, KILLED, restarted, "one member's restart").await;

        // The whole committee.
        sim.context.sleep(Duration::from_secs(5)).await;
        let before: Vec<u64> = (0..N).map(|i| tip(&sim, i)).collect();
        for i in 0..N {
            sim.kill(i).await;
        }
        sim.context.sleep(DOWN).await;
        let restarted = ms(sim.context.current());
        sim.start_all().await;
        let after: Vec<u64> = (0..N).map(|i| tip(&sim, i)).collect();
        for i in 0..N {
            assert!(
                after[i] >= before[i],
                "member {i} restarted at height {} below its {} before the kill",
                after[i],
                before[i]
            );
        }
        let all = finalizes_after(&sim, 0, restarted, "the committee's restart").await;
        let loaded = loop {
            let built = sim.meter.built_between(restarted, u64::MAX);
            if let Some((_, b)) = built
                .iter()
                .find(|(block, b)| b.payments > 0 && sim.meter.finalized_at(0, block).is_some())
            {
                break b.at - restarted;
            }
            assert!(
                ms(sim.context.current()) - restarted <= RESUME.as_millis() as u64,
                "no loaded block finalized within {RESUME:?} of the committee's restart"
            );
            sim.context.sleep(STEP).await;
        };

        sim.context.sleep(Duration::from_secs(5)).await;
        let report = sim.finish(from, Duration::from_secs(5)).await;
        let tips = sim.agreed_tips().await;
        println!(
            "m1_kill_and_committee_restart: member {KILLED} tripped at {tripped:?}, finalized \
             {one} ms after its restart; committee tips before {before:?}, after the restart \
             {after:?}; member 0 finalized {all} ms after it, the first loaded block built {loaded} \
             ms after it; tips {tips:?}\n{report}"
        );
        assert!(report.payments > 0, "no loaded block finalized");
    });
}

/// One member killed inside a finalize vote's send, then the whole committee killed and
/// restarted together; finality resumes and no vote is released twice.
#[test]
fn m1_kill_and_committee_restart() {
    kill_and_committee_restart(0x6b);
}
