//! F6's stall-and-recover run (M1 PR 2d3, decision 0037; the real node since PR 6e). n = 7, each
//! member `kestrel_node`'s validator, loaded with real transfers and paying decision 0042's
//! measured costs: 112 ms of simulated time per block its store executes and 35 ms per new
//! commit, cached or executed (`coded/probe.rs`). After a healthy minute every finalize vote is
//! dropped for a few minutes (2 in the suite, 5 nightly), so views advance on certified
//! notarizations and nothing finalizes. One minute into the stall member 6 is killed and
//! restarted 10 s later: its cache is lost, so its first certification executes the whole path
//! above its committed block again. When the filter lifts, finalization resumes and every member
//! executes to the same headers.
//!
//! Checked against the real proposer (PR 6 requirement 6; storage F6):
//! - no block more than `EMPTY_PAST` (K = 256) above its proposer's committed height carries a
//!   transfer, and at least one block during the stall is beyond K;
//! - a block built after the catch-up carries transfers;
//! - decision 0042's premise: no certification misses its view's deadline, for the members that
//!   stay up, during the stall or after it lifts. A miss is a view whose notarization a member
//!   reported without its finalize vote following: CW's voter votes finalize only once
//!   certification succeeded, and nullifies instead at the certification timeout (1.5 s from view
//!   entry) or on a refusal; a cancelled certification sends neither. One cancellation is no miss
//!   (decision 0056): the member reported that view's finalization within 1.5 s of entering the
//!   view, with no nullify vote of its own there and no refusal of the view logged by any member
//!   (a voter may hold the nullify after a refusal). The run reports how many it excused. The
//!   restarted member may miss only from its restart until 10 s after its first certification (its
//!   first finalize vote), besides the certifications in flight when it was killed; the run
//!   reports the window it used.
//!
//! It reports the stall's depth, each store's deepest rebuild, the time from the lift to the
//! first new commit, and the process's resident memory through the run.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use commonware_runtime::{Clock as _, Metrics as _, Runner as _};
use kestrel_execution::store::EMPTY_PAST;
use kestrel_node::engine::Timeouts;

use crate::capture::Refusals;
use crate::coded::probe::Costs;
use crate::coded::run::Coded;
use crate::coded::votes::Kind;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::{Built, ms};
use crate::network::Home;

const N: usize = 7;
const RESTARTED: usize = 6;
const STEP: Duration = Duration::from_millis(100);
/// The restarted member's allowance after its first certification (decision 0042).
const REBUILD_GRACE: u64 = 10_000;
/// Notarizations this recent at the end are still within their deadline, so not judged.
const SETTLING: u64 = 2_000;

/// Resident memory now and at its peak since the last reset, in MiB; zero off Linux.
fn resident() -> (u64, u64) {
    if cfg!(target_os = "linux") {
        crate::measure::million::resident()
    } else {
        (0, 0)
    }
}

/// Every store's `rebuild_depth_max` sample, labels included: the most ancestors one
/// certification executed again (the certified block not counted).
fn rebuild_depths(sim: &Coded) -> Vec<String> {
    sim.context
        .encode()
        .lines()
        .filter(|l| !l.starts_with('#') && l.contains("rebuild_depth_max"))
        .map(str::to_owned)
        .collect()
}

/// The highest committed height among the running members, their headers checked to agree.
async fn highest(sim: &Coded) -> u64 {
    sim.agreed_tips()
        .await
        .into_iter()
        .flatten()
        .max()
        .unwrap_or(0)
}

/// Whether `view`'s certification, which sent no finalize vote, was cancelled harmlessly (decision
/// 0056): the member saw that view's block finalized within the deadline from entering the view,
/// sent no nullify vote there, and no member refused it (`refused`).
fn cancelled_in_time(
    view: u64,
    entered: Option<SystemTime>,
    finalized: Option<SystemTime>,
    nullified: bool,
    refused: &BTreeSet<u64>,
) -> bool {
    let in_time = entered.zip(finalized).is_some_and(|(entered, finalized)| {
        finalized
            .duration_since(entered)
            .is_ok_and(|after| after <= Timeouts::HOME.certification)
    });
    in_time && !nullified && !refused.contains(&view)
}

/// Views with no finalize vote: (view, when the member reported the notarization).
type Views = Vec<(u64, u64)>;

/// Member `i`'s certification misses, and the cancelled certifications excused: the views it
/// reported notarized from `from` on, up to `until`, with no finalize vote of its own. `refused`
/// is every view some member refused to certify.
fn misses(sim: &Coded, refused: &BTreeSet<u64>, i: usize, from: u64, until: u64) -> (Views, Views) {
    sim.probe
        .notarized(i)
        .into_iter()
        .filter(|&(_, at)| at >= from && at + SETTLING <= until)
        .filter(|&(view, _)| sim.votes.sent(i, view, Kind::Finalize).is_none())
        .partition(|&(view, _)| {
            !cancelled_in_time(
                view,
                sim.probe.entered_at(i, view),
                sim.probe.finalized_at(i, view),
                sim.votes.sent(i, view, Kind::Nullify).is_some(),
                refused,
            )
        })
}

/// The finalized blocks, by digest, with their build records.
fn blocks(sim: &Coded) -> Vec<Built> {
    sim.meter
        .built_between(0, u64::MAX)
        .into_iter()
        .map(|(_, b)| b)
        .filter(|b| b.height > 0)
        .collect()
}

/// One run: a stall of `minutes`, with `RESTARTED` killed one minute in and restarted 10 s
/// later.
fn stall_recover(seed: u64, minutes: u64) {
    let refusals = Refusals::default();
    let refused = refusals.0.clone();
    let _capture = tracing::subscriber::set_default(refusals);
    runner(seed, Duration::from_secs(minutes * 60 + 900)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::LOADED,
        )
        .await;
        sim.charge(Costs::MEASURED);
        sim.start_all().await;
        let (started, _) = resident();
        sim.context.sleep(Duration::from_secs(60)).await;
        let (healthy, _) = resident();
        assert!(highest(&sim).await > 0, "nothing finalized while healthy");

        sim.votes.drop_finalizes(true);
        let stalled_at = ms(sim.context.current());
        if cfg!(target_os = "linux") {
            crate::measure::million::reset_peak();
        }
        sim.context.sleep(Duration::from_secs(2)).await;
        let frozen = highest(&sim).await;
        sim.context.sleep(Duration::from_secs(58)).await;
        let killed = ms(sim.context.current());
        sim.kill(RESTARTED).await;
        sim.context.sleep(Duration::from_secs(10)).await;
        let restarted = ms(sim.context.current());
        sim.start(RESTARTED).await;
        sim.context
            .sleep(Duration::from_secs(minutes * 60 - 70))
            .await;
        let (stalled, peak) = resident();
        assert_eq!(highest(&sim).await, frozen, "finalized during the stall");

        sim.votes.drop_finalizes(false);
        let lifted = sim.context.current();
        let lifted_ms = ms(lifted);
        let since = |sim: &Coded| sim.context.current().duration_since(lifted).unwrap();
        while highest(&sim).await == frozen {
            assert!(
                since(&sim) < Duration::from_secs(60),
                "no finalization within 60 s of the lift"
            );
            sim.context.sleep(STEP).await;
        }
        // Sampled every 100 ms: the first block a member committed after the lift.
        let resumed = since(&sim);
        // The stall's chain ends below the first block built after the lift. The members that
        // stayed up commit it within 60 s of the lift; the restarted one, catching up through
        // CW's consensus and marshal, within 5 minutes. Each tip's header equals the most
        // advanced member's, and headers chain by parent digest, so so does each chain.
        let target = loop {
            let after = blocks(&sim)
                .into_iter()
                .filter(|b| b.at > lifted_ms)
                .map(|b| b.height)
                .min();
            if let Some(height) = after {
                break height;
            }
            assert!(
                since(&sim) < Duration::from_secs(60),
                "nothing built after the lift"
            );
            sim.context.sleep(STEP).await;
        };
        let mut stayed_up = None;
        loop {
            let at: Vec<u64> = sim
                .agreed_tips()
                .await
                .into_iter()
                .map(|h| h.unwrap_or(0))
                .collect();
            let up = at
                .iter()
                .enumerate()
                .all(|(i, &h)| i == RESTARTED || h >= target);
            if up && stayed_up.is_none() {
                stayed_up = Some(since(&sim));
            }
            if up && at[RESTARTED] >= target {
                break;
            }
            assert!(
                up || since(&sim) < Duration::from_secs(60),
                "members short of {target} 60 s after the lift: tips {at:?}"
            );
            assert!(
                since(&sim) < Duration::from_secs(300),
                "the restarted member short of {target} 5 minutes after the lift: tips {at:?}"
            );
            sim.context.sleep(STEP).await;
        }
        let stayed_up = stayed_up.expect("set before the loop ends");
        let caught_up = ms(sim.context.current());
        // A block built after the catch-up, carrying transfers.
        while !blocks(&sim)
            .iter()
            .any(|b| b.at > caught_up && b.payments > 0)
        {
            assert!(
                ms(sim.context.current()) - caught_up < 30_000,
                "no transfer carried after the catch-up"
            );
            sim.context.sleep(STEP).await;
        }
        // The restarted member's first certification since its restart: its first finalize vote.
        let first_finalize = |sim: &Coded| {
            sim.votes
                .sent_by(RESTARTED)
                .into_iter()
                .filter(|((_, kind), (_, at))| *kind == Kind::Finalize && *at >= restarted)
                .map(|(_, (_, at))| at)
                .min()
        };
        while first_finalize(&sim).is_none() {
            if ms(sim.context.current()) - caught_up > 120_000 {
                let notarized = sim.probe.notarized(RESTARTED);
                let after: Vec<_> = notarized
                    .iter()
                    .filter(|(_, at)| **at >= restarted)
                    .collect();
                let others = sim.probe.notarized(0).keys().next_back().copied();
                let nullifies = sim
                    .votes
                    .sent_by(RESTARTED)
                    .into_iter()
                    .filter(|((_, kind), (_, at))| *kind == Kind::Nullify && *at >= restarted)
                    .count();
                unreachable!(
                    "the restarted member never certified after its restart: tip {:?}, \
                     {} notarizations reported since (first {:?}, last {:?}), {nullifies} \
                     nullify votes since, member 0's last notarized view {others:?}",
                    sim.tip(RESTARTED).map(|t| t.height),
                    after.len(),
                    after.first(),
                    after.last(),
                );
            }
            sim.context.sleep(STEP).await;
        }
        // Observed past the restarted member's window, with its last views settled (Codex 6e
        // round 1).
        let first = first_finalize(&sim).unwrap_or(0);
        let past = (first + REBUILD_GRACE + 2 * SETTLING).saturating_sub(ms(sim.context.current()));
        sim.context.sleep(Duration::from_millis(past)).await;
        let end = ms(sim.context.current());

        // F6 against the real proposer: K bounds what a block far above its proposer's
        // committed height carries.
        let built = blocks(&sim);
        let above = |b: &Built| b.height.saturating_sub(sim.probe.committed_at(b.by, b.at));
        let carrying: Vec<&Built> = built
            .iter()
            .filter(|b| above(b) > EMPTY_PAST && b.payments > 0)
            .collect();
        assert!(
            carrying.is_empty(),
            "transfers more than K above the proposer: {carrying:?}"
        );
        let beyond = built
            .iter()
            .filter(|b| b.at >= stalled_at && b.at < lifted_ms && above(b) > EMPTY_PAST)
            .count();
        assert!(beyond > 0, "no proposal beyond K during the stall");
        let depth = built
            .iter()
            .filter(|b| b.at < lifted_ms)
            .map(|b| b.height)
            .max()
            .unwrap_or(frozen)
            - frozen;

        // Decision 0042's premise: no deadline misses for the members that stayed up.
        let refused = refused.lock().clone();
        let mut stayed: BTreeMap<usize, Views> = BTreeMap::new();
        let mut excused: BTreeMap<usize, Views> = BTreeMap::new();
        for i in (0..N).filter(|&i| i != RESTARTED) {
            let (missed, cancelled) = misses(&sim, &refused, i, stalled_at, end);
            if !missed.is_empty() {
                stayed.insert(i, missed);
            }
            if !cancelled.is_empty() {
                excused.insert(i, cancelled);
            }
        }
        assert!(
            stayed.is_empty(),
            "certifications missed their deadline, (member, [(view, at)]): {stayed:?}; \
             cancelled in time and excused: {excused:?}"
        );
        // The restarted member: only from its restart until 10 s after its first certification,
        // and the certifications its kill cut short.
        let first_certification = first_finalize(&sim).unwrap_or(end);
        let window_end = first_certification + REBUILD_GRACE;
        // A view notarized within one certification timeout of the kill was certifying then.
        let timeout = Timeouts::HOME.certification.as_millis() as u64;
        let cut_short = killed.saturating_sub(timeout);
        let (restarted_misses, restarted_excused) =
            misses(&sim, &refused, RESTARTED, stalled_at, end);
        let outside: Vec<_> = restarted_misses
            .iter()
            .filter(|&&(_, at)| at < cut_short || at > window_end)
            .collect();
        assert!(
            outside.is_empty(),
            "the restarted member missed outside its window: {outside:?}"
        );
        let used = restarted_misses.iter().map(|&(_, at)| at).max();

        let (ended, _) = resident();
        println!(
            "m1_stall_recover: {depth} blocks certified above height {frozen} in the \
             {minutes}-minute stall, {beyond} of them beyond K; ancestors executed again, \
             deepest per store {:?}, at {} ms a block and {} ms a commit; a member's first \
             commit {} ms after the lift; the members that stayed up at height {target} {} ms \
             after it, and the restarted one {} ms after it; no deadline miss for the members \
             that stayed up, {} of their certifications cancelled by a finalization in time and \
             excused, (member, [(view, at)]): {excused:?}; the restarted member missed {} views \
             ({} more excused), the last {} ms after its \
             restart (its window: until {} ms after it, 10 s after its first certification); \
             the process's resident memory (VmRSS, VmHWM) {started} MiB at start, {healthy} MiB \
             after the healthy minute, {stalled} MiB at the stall's end (peak {peak}), {ended} \
             MiB after recovery",
            rebuild_depths(&sim),
            Costs::MEASURED.executed.as_millis(),
            Costs::MEASURED.commit.as_millis(),
            resumed.as_millis(),
            stayed_up.as_millis(),
            caught_up - lifted_ms,
            excused.values().map(Vec::len).sum::<usize>(),
            restarted_misses.len(),
            restarted_excused.len(),
            used.map_or(0, |at| at.saturating_sub(restarted)),
            window_end - restarted,
        );
        sim.check().await;
    });
}

/// Decision 0056's rule. The first two cases are what the nightly runs of 2026-12-16, 12-17,
/// 12-19 and 12-20 counted as misses (seed 0x2d3, member 5 in view 429 and member 1 in view 430).
#[test]
fn only_a_timely_finalization_excuses_a_certification() {
    let at = |ms: u64| Some(UNIX_EPOCH + Duration::from_millis(ms));
    let none = BTreeSet::new();
    let in_time = |entered, finalized| cancelled_in_time(429, entered, finalized, false, &none);
    assert!(in_time(at(191_316), at(192_311)));
    assert!(in_time(at(192_269), at(192_747)));
    // The deadline itself, and a nanosecond past it.
    let deadline = at(1_000).map(|t| t + Timeouts::HOME.certification);
    assert!(in_time(at(1_000), deadline));
    let late = deadline.map(|t| t + Duration::from_nanos(1));
    assert!(!in_time(at(1_000), late));
    // No finalization, no entry, and a finalization before the entry recorded (the member jumped
    // past the view).
    assert!(!in_time(at(1_000), None));
    assert!(!in_time(None, at(1_200)));
    assert!(!in_time(at(1_000), at(999)));
    // A nullify vote (a timeout, or a refusal), and a refusal no nullify vote shows.
    assert!(!cancelled_in_time(429, at(1_000), at(1_200), true, &none));
    let refused = BTreeSet::from([429]);
    assert!(!cancelled_in_time(
        429,
        at(1_000),
        at(1_200),
        false,
        &refused
    ));
    assert!(cancelled_in_time(
        430,
        at(1_000),
        at(1_200),
        false,
        &refused
    ));
}

/// Nightly since 6e: about 14 minutes of wall-clock with the real node. Seed 0x2d3 is decision
/// 0056's regression run: when that was written, two certifications were cancelled by a
/// finalization in time.
#[test]
#[ignore = "long simulation: nightly (about 15 minutes; owner, #91)"]
fn m1_stall_recover() {
    stall_recover(0x2d3, 2);
}

/// Five minutes (nightly).
#[test]
#[ignore = "long simulation: nightly"]
fn m1_stall_recover_five_minutes() {
    stall_recover(0x2d4, 5);
}
