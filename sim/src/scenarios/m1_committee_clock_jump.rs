//! Every member's wall clock is stepped (execution AP4, BV2). n = 7, idle. Each member's clock is
//! the runtime's plus its offset (`ns::Skew`): `current` jumps, and deadlines set before the step
//! fire as a stepped wall clock makes them, while the 1 s watcher's timer runs on.
//!
//! - **1 hour forward:** each member's watcher sees the jump and pauses for 60 s: `verify` stays
//!   pending and `propose` returns nothing. Bar: member 0's committed tip does not move from 5 s
//!   after the step (blocks already in flight) to 55 s after it, and it moves again within
//!   `RESUME` of the step, with the new blocks stamped on the stepped clocks.
//! - **1 minute back:** the last block is now about a minute ahead of every clock. Bar: no member
//!   commits a block more than 1 s ahead of its clock (BV2), and finality resumes within `RESUME`
//!   of the step, once the clocks pass the last block's time.
//!
//! With AP4's pause disabled, the forward step's tip keeps moving during the pause.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 7;
const HOUR_MS: i64 = 3_600_000;
const MINUTE_MS: i64 = 60_000;
/// From a step to a new committed block at member 0: the 60 s pause, with room.
const RESUME: Duration = Duration::from_secs(90);
const STEP: Duration = Duration::from_millis(100);

fn tip(sim: &Coded) -> (u64, u64) {
    let header = sim.tip(0).expect("member 0 runs");
    (header.height, header.timestamp_ms)
}

/// Member `i`'s clock, the runtime's plus its offset, in ms.
fn clock(sim: &Coded, i: usize) -> u64 {
    let skew = sim.members[i]
        .skew
        .load(std::sync::atomic::Ordering::Relaxed);
    ms(sim.context.current()).saturating_add_signed(skew)
}

/// Waits until member 0 commits a block proposed since `from` (ms), checking at each step that
/// no running member's tip proposed since then is more than 1 s ahead of its clock. A block
/// verified before the step may still commit after it. Returns when, in ms after `from`, and the
/// newest time of a block proposed before `from` that member 0 committed.
async fn resumes(sim: &Coded, from: u64) -> (u64, u64) {
    let mut before = 0;
    loop {
        let built: Vec<_> = sim.meter.built_between(from, u64::MAX);
        for i in 0..N {
            let tip = sim
                .tip(i)
                .filter(|t| built.iter().any(|(d, _)| *d == t.digest));
            if let Some(t) = tip {
                let now = clock(sim, i);
                assert!(
                    t.timestamp_ms <= now + 1_000,
                    "member {i} committed height {} at {} ms, {} ms ahead of its clock",
                    t.height,
                    t.timestamp_ms,
                    t.timestamp_ms - now
                );
            }
        }
        let at = ms(sim.context.current()) - from;
        let (_, stamped) = tip(sim);
        if sim
            .tip(0)
            .is_some_and(|t| built.iter().any(|(d, _)| *d == t.digest))
        {
            return (at, before);
        }
        before = before.max(stamped);
        assert!(
            at <= RESUME.as_millis() as u64,
            "finality did not resume within {RESUME:?}"
        );
        sim.context.sleep(STEP).await;
    }
}

fn clock_jump(seed: u64) {
    runner(seed, Duration::from_secs(600)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::IDLE,
        )
        .await;
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(10)).await;

        // One hour forward.
        sim.step_clocks(HOUR_MS);
        let stepped = ms(sim.context.current());
        sim.context.sleep(Duration::from_secs(5)).await;
        let (held, _) = tip(&sim);
        sim.context.sleep(Duration::from_secs(50)).await;
        assert_eq!(tip(&sim).0, held, "committed during AP4's pause");
        let (forward, _) = resumes(&sim, stepped).await;
        let (height, stamped) = tip(&sim);
        assert!(
            stamped + 2_000 >= clock(&sim, 0),
            "height {height} is not stamped on the stepped clock"
        );

        // One minute back.
        sim.context.sleep(Duration::from_secs(10)).await;
        sim.step_clocks(-MINUTE_MS);
        let stepped = ms(sim.context.current());
        let (back, last_ms) = resumes(&sim, stepped).await;
        assert!(
            clock(&sim, 0) + 1_000 >= last_ms,
            "resumed before the clocks reached the last block's time"
        );
        println!(
            "m1_committee_clock_jump: forward, held at height {held} and resumed {forward} ms \
             after the step; back, the last block before it was {} ms ahead and finality \
             resumed {back} ms after the step",
            last_ms.saturating_sub(stepped.saturating_add_signed(HOUR_MS - MINUTE_MS)),
        );

        sim.context.sleep(Duration::from_secs(10)).await;
        sim.check().await;
        sim.agreed_tips().await;
    });
}

/// Every clock jumps an hour forward, then steps a minute back; finality pauses and resumes.
#[test]
fn m1_committee_clock_jump() {
    clock_jump(0xc1);
}
