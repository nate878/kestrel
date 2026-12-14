//! f members withhold finalize votes, and an honest member's restart ends the stall (owner,
//! 2026-12-14). n = 7, idle, paying decision 0042's costs. Members 1 and 2 (f = 2) drop every
//! finalize vote they send from 20 s on; the five honest members still finalize. Member 6 is
//! then killed: four finalize votes are short of the quorum, so views advance on certified
//! notarizations and nothing finalizes. It restarts `DOWN` later, more than 10 s into the stall.
//!
//! Bar: finality resumes within `RESUME` of its restart, before it reaches the others' view: its
//! finalize votes on views notarized while it was down complete their quorums. That needs it to
//! certify blocks over 10 s old (decision 0050): with BV2's old 10 s lower bound it fails.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::probe::Costs;
use crate::coded::run::Coded;
use crate::coded::votes::Kind;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 7;
const WITHHOLDING: [usize; 2] = [1, 2];
const RESTARTED: usize = 6;
/// How long member 6 is down: the stall starts at its kill.
const DOWN: Duration = Duration::from_secs(12);
/// From its restart to a new finalization at member 0.
const RESUME: Duration = Duration::from_secs(10);
const STEP: Duration = Duration::from_millis(100);

fn ms_of(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).expect("a short run")
}

fn tip(sim: &Coded, i: usize) -> u64 {
    sim.tip(i).map_or(0, |t| t.height)
}

/// Member `i`'s highest view of a vote of `kind` it sent, if any.
fn highest(sim: &Coded, i: usize, kind: Kind) -> u64 {
    let votes = sim.votes.sent_by(i).into_iter();
    votes
        .filter(|((_, k), _)| *k == kind)
        .map(|((v, _), _)| v)
        .max()
        .unwrap_or(0)
}

/// Member `i`'s finalize votes sent in `(after, ..)` views at or after `since`: (view, ms).
fn finalizes_since(sim: &Coded, i: usize, after: u64, since: u64) -> Vec<(u64, u64)> {
    let votes = sim.votes.sent_by(i).into_iter();
    votes
        .filter(|((v, k), (_, at))| *k == Kind::Finalize && *v > after && *at >= since)
        .map(|((v, _), (_, at))| (v, at))
        .collect()
}

/// The tips of the honest members still running, checked as one chain.
async fn honest_tips(sim: &mut Coded) -> Vec<u64> {
    let tips = sim.agreed_tips().await;
    let honest = (0..N).filter(|i| !WITHHOLDING.contains(i) && *i != RESTARTED);
    honest.map(|i| tips[i].unwrap_or(0)).collect()
}

fn withheld_finality(seed: u64) {
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::IDLE,
        )
        .await;
        sim.charge(Costs::MEASURED);
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(20)).await;

        // Five honest members finalize without the two that withhold.
        sim.votes.withhold_finalizes(WITHHOLDING);
        let before = tip(&sim, 0);
        sim.context.sleep(Duration::from_secs(5)).await;
        assert!(
            tip(&sim, 0) > before,
            "five honest members did not finalize"
        );

        // Member 6's kill starts the stall.
        let own_finalized = highest(&sim, RESTARTED, Kind::Finalize);
        sim.kill(RESTARTED).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        // The withholding members count their own finalize votes and do finalize; the honest
        // ones stall.
        let frozen = honest_tips(&mut sim).await;
        sim.context.sleep(DOWN - Duration::from_secs(2)).await;
        assert_eq!(
            honest_tips(&mut sim).await,
            frozen,
            "finalized during the stall"
        );
        let restarted = ms(sim.context.current());
        let others_at = sim.probe.notarized(0).keys().next_back().copied();
        sim.start(RESTARTED).await;

        // Finality resumes within `RESUME`, before member 6 reaches the others' view.
        let resumed = loop {
            if tip(&sim, 0) > frozen[0] {
                break ms(sim.context.current());
            }
            sim.context.sleep(STEP).await;
            assert!(
                ms(sim.context.current()) - restarted < 4 * ms_of(RESUME),
                "finality never resumed"
            );
        };
        let completing = finalizes_since(&sim, RESTARTED, own_finalized, restarted);
        let first = completing.iter().copied().min_by_key(|&(_, at)| at);
        let nullified: Vec<u64> = sim
            .votes
            .sent_by(RESTARTED)
            .into_iter()
            .filter(|((_, k), (_, at))| *k == Kind::Nullify && *at >= restarted)
            .filter(|(_, (_, at))| first.is_none_or(|(_, f)| *at <= f))
            .map(|((v, _), _)| v)
            .collect();
        let current = sim
            .probe
            .notarized(0)
            .into_iter()
            .filter(|&(_, at)| at <= resumed)
            .map(|(v, _)| v)
            .max()
            .unwrap_or(0);
        let report = format!(
            "member {RESTARTED} restarted at member 0's view {others_at:?}; finality resumed {} \
             ms after its restart (bar {RESUME:?}), member 0 at view {current}; its first \
             finalize vote after the restart: {:?} (view, ms after the restart); views it \
             nullified before that: {nullified:?}",
            resumed - restarted,
            first.map(|(v, at)| (v, at - restarted)),
        );
        println!("m1_withheld_finality: {report}");
        assert!(resumed - restarted <= ms_of(RESUME), "too slow: {report}");
        assert!(
            first.is_some_and(|(v, at)| at <= resumed && v < current),
            "not through finalize votes on views notarized while it was down: {report}"
        );

        // Every member, the withholding ones included, keeps one chain to the end.
        sim.context.sleep(Duration::from_secs(30)).await;
        sim.check();
        sim.agreed_tips().await;
    });
}

/// f members withhold finalize votes; an honest member restarted more than 10 s into the stall
/// completes the quorums, and finality resumes within 10 s, before it reaches the current view.
/// Fails at the pin: the member nullifies each old view at its timeout before L3's reply brings
/// the view's notarization, and a nullify withholds its finalize vote in that view (Simplex's
/// same-term vote safety), so finality resumes only once it reaches the others' view (STATUS).
#[test]
#[ignore = "fails: finality resumes only at the current view; the owner's decision (STATUS)"]
fn m1_withheld_finality_resumes() {
    withheld_finality(0xf1);
}
