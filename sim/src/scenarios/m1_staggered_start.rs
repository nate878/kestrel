//! Members that start at different times (the slow-rejoin handoff, STATUS): each member's time
//! from its own start to its first notarize or finalize vote and its first finalization, with
//! every scenario check. A member that starts after its first view's leader has sent its
//! notarize cannot verify that view's votes (CW's batcher waits for the leader's proposal), and
//! with no routine certificate broadcast (consensus L1) it leaves through L3, which asks from
//! its first leader timeout. It can then land in a view whose leader's vote it dropped while
//! behind, and wait one more cycle. The figures are printed; every member must vote and
//! finalize, and the member that starts 400 ms late must vote within 3 s.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::run::Coded;
use crate::coded::votes::Kind;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;

fn ms_of(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).expect("a short run")
}
use crate::network::Home;

const N: usize = 7;
const RUN: Duration = Duration::from_secs(20);

/// One member's join, in ms after its launch (the moment its channels register).
#[derive(Debug)]
struct Joined {
    /// When it launched, in ms after the first member's offset.
    launched: u64,
    /// Its first notarize or finalize: (ms, view).
    voted: Option<(u64, u64)>,
    /// Its first finalization reported.
    finalized: Option<u64>,
}

/// Starts member `i` `at[i]` ms after the first, runs every member to `RUN` after the first
/// offset, idle, checks and returns each member's join.
fn run(seed: u64, at: [u64; N]) -> Vec<Joined> {
    runner(seed, RUN + Duration::from_secs(60)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::IDLE,
        )
        .await;
        let t0 = ms(sim.context.current());
        let offsets: Vec<Duration> = at.iter().map(|&a| Duration::from_millis(a)).collect();
        let launched = sim.start_staggered(&offsets).await;
        let end = t0 + ms_of(RUN);
        let now = ms(sim.context.current());
        sim.context
            .sleep(Duration::from_millis(end.saturating_sub(now)))
            .await;
        let built = sim.meter.built_between(0, u64::MAX);
        let joined = (0..N)
            .map(|i| {
                let since = |t: u64| t.saturating_sub(launched[i]);
                let voted = sim
                    .votes
                    .sent_by(i)
                    .into_iter()
                    .filter(|((_, kind), _)| *kind != Kind::Nullify)
                    .min_by_key(|(_, (_, t))| *t)
                    .map(|((view, _), (_, t))| (since(t), view));
                let finalized = built
                    .iter()
                    .filter_map(|(block, _)| sim.meter.finalized_at(i, block))
                    .min()
                    .map(since);
                Joined {
                    launched: launched[i] - t0,
                    voted,
                    finalized,
                }
            })
            .collect();
        // A bounded drain: no new finalize vote leaves from here, so marshal can deliver the
        // finalized blocks (M3 reads a block's parent at its delivery). Every report, from the
        // run and the drain, stays in the checks.
        sim.votes.drop_finalizes(true);
        sim.context.sleep(Duration::from_secs(3)).await;
        sim.check().await;
        joined
    })
}

fn report(name: &str, at: [u64; N], joined: &[Joined]) {
    println!("{name}");
    for (i, j) in joined.iter().enumerate() {
        println!(
            "  member {i}: due at {} ms, launched at {} ms; first vote {:?} (ms, view); first \
             finalization {:?} ms",
            at[i], j.launched, j.voted, j.finalized
        );
        assert!(j.voted.is_some(), "{name}: member {i} never voted");
        assert!(j.finalized.is_some(), "{name}: member {i} never finalized");
    }
}

#[test]
fn m1_staggered_start() {
    let spread = [0, 410, 90, 500, 250, 330, 160];
    report("0-500 ms apart", spread, &run(0x5a01, spread));
    let one_late = [0, 0, 0, 0, 0, 20, 0];
    report("one 20 ms late", one_late, &run(0x5a02, one_late));
    let after_first_view = [0, 0, 0, 0, 0, 400, 0];
    let late = run(0x5a03, after_first_view);
    report(
        "one 400 ms late (after view 1's leader voted)",
        after_first_view,
        &late,
    );
    // L3 asks from the first timeout (consensus L3): the late member is voting within 3 s.
    let (voted, _) = late[5].voted.expect("checked by report");
    assert!(
        voted <= 3_000,
        "the 400 ms late member first voted at {voted} ms"
    );
}
