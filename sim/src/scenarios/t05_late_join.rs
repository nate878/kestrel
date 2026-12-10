//! T5 (L3, B4): late join. One member starts after the rest are far ahead; it catches up and
//! votes again. Its L3 recovery check by finalization is the same run: every certificate-channel
//! message to it is dropped, and the rest are past its first view + 3 when it starts, so only
//! L3 can bring it in. The sim has no marshal, so B4's block sync is not exercised here.

use std::time::Duration;

use commonware_consensus::types::View;
use commonware_runtime::{Clock as _, Runner as _};

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::l3::{self, Kind, Lagging};
use crate::network::Home;

const LATE: usize = 6;

/// One run on `seed`: `LATE` starts `after` the rest. Returns what it did, and whether it went
/// on to finalize a view the rest finalized after it started.
fn late(seed: u64, l3: bool, after: Duration) -> (Lagging, bool) {
    l3::with_l3(l3, || {
        runner(seed, after + Duration::from_secs(300)).start(|context| async move {
            let mut sim = Sim::new(context, Validators::equal(7), Home::healthy(seed)).await;
            let mut log = l3::Log::default();
            sim.inbound[LATE].drop_certificates(true);
            for i in (0..7).filter(|&i| i != LATE) {
                sim.start(i).await;
            }
            sim.context.sleep(after).await;
            let joined_at = sim.last_finalized(0);
            sim.start(LATE).await;
            l3::settle(&sim, &mut log, LATE, View::zero()).await;
            let caught_up = sim.last_finalized(LATE) > joined_at;
            sim.check(&[]);
            (l3::lagging(&sim, &mut log, LATE, View::zero()), caught_up)
        })
    })
}

fn run(seed: u64, after: Duration) {
    let (on, caught_up) = late(seed, true, after);
    let (off, _) = late(seed, false, after);
    l3::assert_recovery(&on, &off, Kind::Finalization);
    assert!(
        caught_up,
        "the late member never finalized past where it joined"
    );
}

#[test]
fn t5_late_join() {
    run(51, Duration::from_secs(30));
}

/// The spec's five minutes (nightly).
#[test]
#[ignore = "long simulation: nightly"]
fn t5_late_join_five_minutes() {
    run(52, Duration::from_secs(300));
}
