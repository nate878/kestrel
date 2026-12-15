//! S4 catch-up (storage spec G5): every member executes each finalized block marshal delivers
//! before acknowledging it. A member that starts late catches up through marshal's backfill to
//! the same headers and roots as the others. A member killed after committing a block but
//! before acknowledging it is redelivered that block on restart, and goes on.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::network::Home;

const STEP: Duration = Duration::from_millis(100);

async fn wait(sim: &Coded, limit: Duration, what: &str, done: impl AsyncFn(&Coded) -> bool) {
    let mut waited = Duration::ZERO;
    while !done(sim).await {
        assert!(waited < limit, "{what}: not within {limit:?}");
        sim.context.sleep(STEP).await;
        waited += STEP;
    }
}

/// Member `i`'s tip height, checked against the most advanced member's header there.
async fn agreed(sim: &Coded, i: usize) -> Option<u64> {
    sim.agreed_tips().await[i]
}

#[test]
fn s4_offline_member_catches_up() {
    runner(0x54c0, Duration::from_secs(400)).start(|context| async move {
        let n = 7;
        let mut sim = Coded::new(
            context,
            Validators::equal(n),
            Home::healthy(0x54c0),
            Load::LOADED,
        )
        .await;
        let (late, held, at) = (3, 1, 10);
        // Crash before acknowledgement: `held` commits block `at` and never acknowledges it.
        sim.probe.hold(Some((held, at)));
        for i in (0..n).filter(|&i| i != late) {
            sim.start(i).await;
        }
        wait(
            &sim,
            Duration::from_secs(60),
            "held acknowledgement",
            async |sim| sim.probe.held(),
        )
        .await;
        // Read without the store's lock, which the held commit keeps (Codex 6e round 1).
        assert_eq!(sim.tip(held).map(|t| t.height), Some(at));
        sim.kill(held).await;
        sim.probe.hold(None);
        sim.start(held).await;

        sim.context.sleep(Duration::from_secs(30)).await;
        let target = sim
            .agreed_tips()
            .await
            .into_iter()
            .flatten()
            .min()
            .expect("running members");
        assert!(target > 2 * at, "too little history to catch up: {target}");
        sim.start(late).await;

        wait(&sim, Duration::from_secs(120), "catch-up", async |sim| {
            for i in [late, held] {
                if agreed(sim, i).await.is_none_or(|h| h < target) {
                    return false;
                }
            }
            true
        })
        .await;
        let redelivered = sim.probe.redelivered(held);
        assert!(
            redelivered.contains(&at),
            "the unacknowledged block {at} was not delivered again: {redelivered:?}"
        );
        for i in 0..n {
            assert!(
                agreed(&sim, i).await.is_some_and(|h| h >= target),
                "member {i}"
            );
        }
        println!("S4 catch-up: members {late} and {held} executed to height {target} and agree");
        sim.check().await;
    });
}
