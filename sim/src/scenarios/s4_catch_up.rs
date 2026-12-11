//! S4 catch-up (storage spec G5): every member executes each finalized block marshal delivers
//! before acknowledging it. A member that starts late catches up through marshal's backfill to
//! the same headers and roots as the reference executor. A member killed after committing a
//! block but before acknowledging it is redelivered that block on restart, and goes on.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::app::Load;
use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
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

/// Member `i`'s tip height, if it matches the reference executor's header there.
async fn agreed(sim: &Coded, i: usize) -> Option<u64> {
    let execution = sim.execution.as_ref().expect("execution enabled");
    let tip = execution.members[i].tip()?;
    let reference = execution.oracle.header_at(tip.height).await;
    assert_eq!(
        reference,
        Some(tip),
        "member {i} disagrees at height {}",
        tip.height
    );
    Some(tip.height)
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
        sim.execute().await;
        let (late, held, at) = (3, 1, 10);
        *sim.execution.as_ref().unwrap().members[held].hold.lock() = Some(at);
        for i in (0..n).filter(|&i| i != late) {
            sim.start(i).await;
        }

        // Crash before acknowledgement: `held` commits block `at` and never acknowledges it.
        wait(
            &sim,
            Duration::from_secs(60),
            "held acknowledgement",
            async |sim| *sim.execution.as_ref().unwrap().members[held].held.lock(),
        )
        .await;
        assert_eq!(agreed(&sim, held).await, Some(at));
        sim.kill(held).await;
        *sim.execution.as_ref().unwrap().members[held].hold.lock() = None;
        sim.start(held).await;

        sim.context.sleep(Duration::from_secs(30)).await;
        let target = sim.execution.as_ref().unwrap().oracle.height().await;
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
        let redelivered = *sim.execution.as_ref().unwrap().members[held]
            .redelivered
            .lock();
        assert!(
            redelivered >= 1,
            "the unacknowledged block was not delivered again"
        );
        for i in 0..n {
            assert!(
                agreed(&sim, i).await.is_some_and(|h| h >= target),
                "member {i}"
            );
        }
        println!("S4 catch-up: members {late} and {held} executed to height {target} and agree");
        sim.check();
    });
}
