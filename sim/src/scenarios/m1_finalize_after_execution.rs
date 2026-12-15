//! Finalize only a durable block (root `CLAUDE.md`, "Finalizing"; execution AP1, AP2). n = 7,
//! idle, healthy links. From 5 s, member 3's marshal syncs are held for `HOLD` (`ns::Hold`: a
//! sync of a blob in marshal's partitions completes only once the hold is lifted, and marshal's
//! actor keeps running), so no block it certifies in that time can become durable.
//!
//! Bars:
//! - while held, member 3 still reports notarizations, and its marshal parks syncs;
//! - every finalize vote it sends follows its own report of that view's certification, which
//!   CW makes only once the block is durable (`marshal::core::mailbox::certified`);
//! - it sends no finalize vote while held for a view whose certification it reported after the
//!   hold began;
//! - within `RESUME` of the lift it sends a finalize vote again and finalizes a block built after
//!   the lift.
//!
//! A failing marshal store stops the process (decision 0047): `engine_task_panic_stops_the_runtime`
//! in `kestrel-node` covers it, not this shared-runtime run.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::run::Coded;
use crate::coded::votes::Kind;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 7;
const HELD: usize = 3;
const HOLD: Duration = Duration::from_secs(10);
const RESUME: Duration = Duration::from_secs(5);
const STEP: Duration = Duration::from_millis(100);

fn finalize_after_execution(seed: u64) {
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::IDLE,
        )
        .await;
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(5)).await;

        let held = ms(sim.context.current());
        sim.members[HELD].hold.set(true);
        sim.context.sleep(HOLD).await;
        let parked = sim.members[HELD].hold.parked();
        let lifted = ms(sim.context.current());
        sim.members[HELD].hold.set(false);

        let during = |at: u64| (held..lifted).contains(&at);
        let notarized = sim
            .probe
            .notarized(HELD)
            .values()
            .filter(|&&at| during(at))
            .count();
        assert!(notarized > 0, "member {HELD} notarized nothing while held");
        assert!(
            parked > 0,
            "member {HELD}'s marshal parked no sync while held"
        );

        // Within `RESUME` of the lift: a finalize vote, and a block built after it finalized.
        let resumed = loop {
            let voted = sim
                .votes
                .sent_by(HELD)
                .into_iter()
                .filter(|((_, kind), _)| *kind == Kind::Finalize)
                .map(|(_, (_, at))| at)
                .filter(|&at| at >= lifted)
                .min();
            let built = sim.meter.built_between(lifted, u64::MAX);
            let finalized = built
                .iter()
                .any(|(block, _)| sim.meter.finalized_at(HELD, block).is_some());
            if let (Some(voted), true) = (voted, finalized) {
                break voted - lifted;
            }
            assert!(
                ms(sim.context.current()) - lifted <= RESUME.as_millis() as u64,
                "member {HELD} did not finalize again within {RESUME:?} of the lift"
            );
            sim.context.sleep(STEP).await;
        };

        // Every finalize vote follows the member's own certification of its view; none in the
        // hold for a view certified after it began.
        let certified: std::collections::BTreeMap<u64, u64> = sim
            .probe
            .certified(HELD)
            .into_iter()
            .map(|(view, _, at)| (view, at))
            .collect();
        let mut in_hold = 0;
        for ((view, kind), (_, at)) in sim.votes.sent_by(HELD) {
            if kind != Kind::Finalize {
                continue;
            }
            let cert = certified.get(&view).copied();
            assert!(
                cert.is_some_and(|c| c <= at),
                "member {HELD}'s finalize vote in view {view} at {at} ms before its \
                 certification ({cert:?})"
            );
            if during(at) {
                in_hold += 1;
                assert!(
                    cert.is_some_and(|c| c < held),
                    "member {HELD} sent a finalize vote in view {view} at {at} ms, held since \
                     {held} ms, for a block certified at {cert:?}"
                );
            }
        }

        sim.context.sleep(Duration::from_secs(2)).await;
        sim.check().await;
        let tips = sim.agreed_tips().await;
        println!(
            "m1_finalize_after_execution: member {HELD} held {held}–{lifted} ms: {notarized} \
             notarizations, {parked} syncs parked, {in_hold} finalize votes (certified before \
             the hold); its first finalize vote {resumed} ms after the lift; tips {tips:?}"
        );
    });
}

/// A member whose marshal syncs are held sends no finalize vote until its block is durable,
/// and finalizes again once they complete.
#[test]
fn m1_finalize_after_execution() {
    finalize_after_execution(0xfa);
}
