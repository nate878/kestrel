//! Signer spec, S5 part 1 (decision 0032): power loss in the simulation.
//!
//! P1 runs T1 by power loss. At each flush point that exists before M1, one member halts and,
//! within 1 ms, loses power alone while the others run on. The flush points are the vote journal's sync,
//! before and after, and the block store's write and sync. Its storage becomes what a power cut
//! leaves: the synced contents, plus the write in flight lost, kept as a proper prefix, or kept
//! as a subset of its bytes. The tear is built from the exact write and checked byte for byte
//! before the member restarts.
//!
//! P2 runs T4. The whole committee loses power at a random moment, through the deterministic
//! runtime's crash, with each of Commonware's retention policies; a tear depends on the moment.
//! It restarts together or one by one.
//!
//! In both, the ledger of released votes spans the loss. Each node's synced blocks are reset to
//! what its storage holds afterwards, so B3 judges later finalizes against what survived.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::time::{Duration, SystemTime};

use commonware_consensus::simplex::kestrel_test;
use commonware_consensus::types::View;
use commonware_runtime::deterministic::{self, FaultConfig, PartialWriteMode, WriteConfig};
use commonware_runtime::{Clock as _, Runner as _, Supervisor as _};
use commonware_utils::{NZUsize, probability};
use rand::{RngExt as _, SeedableRng as _, rngs::StdRng, seq::SliceRandom as _};

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::l3;
use crate::ledger::{Ledger, Sent};
use crate::network::Home;

const N: usize = 7;

/// Every member must finalize this many view numbers past the old vote tip; skipped views count.
const MORE_VIEWS: u64 = 100;

/// The design's restart target: voting again within about 10 s.
const REVOTE: Duration = Duration::from_secs(10);

/// The voter journal's write buffer, under a page: each vote's append sends full pages to
/// storage before its sync.
const WRITE_BUFFER: NonZeroUsize = NZUsize!(64);

mod storage;

use storage::{
    Blobs, Entry, Kind, Tear, blocks, durable, earliest_section, install, journal, journaled_view,
    replayed, torn, torn_blobs, whole_blocks,
};

/// A healthy committee with the small journal buffer, finalized to view 5.
async fn committee(context: deterministic::Context, seed: u64) -> Sim {
    let mut sim = Sim::new(context, Validators::equal(N), Home::healthy(seed)).await;
    sim.certify_delay = Duration::from_millis(30);
    sim.write_buffer = WRITE_BUFFER;
    sim.start_all().await;
    sim.finalized(&(0..N).collect::<Vec<_>>(), View::new(5))
        .await;
    sim
}

/// Arms `victim` at `point` and polls every millisecond until it halts there. Returns where the
/// run stands then: the time, each member's latest vote and finalization, and every partition's
/// synced contents except the victim's journal.
async fn halt_at(sim: &Sim, victim: usize, point: &'static str) -> Stand {
    kestrel_test::arm(l3::signer(victim), point);
    let step = Duration::from_millis(1);
    let mut waited = Duration::ZERO;
    while kestrel_test::take_halted() != Some((l3::signer(victim), point)) {
        assert!(
            waited < Duration::from_secs(60),
            "the victim never reached {point}"
        );
        sim.context.sleep(step).await;
        waited += step;
    }
    let views = (0..N)
        .map(|i| (sim.voted_view(i), sim.last_finalized(i)))
        .collect();
    let mut stored = Vec::new();
    for i in 0..N {
        if i != victim {
            stored.push(durable(sim, &journal(i)).await);
        }
        stored.push(durable(sim, &blocks(i)).await);
    }
    (sim.context.current(), views, stored)
}

/// Where a run stands at a halt.
type Stand = (SystemTime, Vec<(View, View)>, Vec<Blobs>);

/// Checks that `entries`, replayed from `image`, hold every vote `node` sent, by view, kind and
/// proposal: each vote was durable before it was sent (J1), so replay must keep it. These
/// fixtures halt before the voter prunes any section, which the image's earliest section must
/// show.
fn assert_holds_sent(sim: &Sim, node: usize, entries: &[Entry], image: &Blobs) {
    let signer = l3::signer(node);
    let mut held: BTreeMap<View, Sent> = BTreeMap::new();
    for (view, vote, _) in entries {
        if let Some((s, kind, proposal)) = vote
            && *s == signer
        {
            let at = held.entry(*view).or_default();
            match kind {
                Kind::Notarize => drop(at.0.insert(proposal.clone())),
                Kind::Finalize => drop(at.1.insert(proposal.clone())),
                Kind::Nullify => at.2 = true,
            }
        }
    }
    let sent = sim.ledger.sent_by(signer);
    let first = sent.keys().next().copied().unwrap_or_default();
    assert!(
        earliest_section(image) <= first,
        "the voter pruned a section these fixtures expect kept"
    );
    let mut checked = 0;
    for (view, (notarized, finalized, nullified)) in &sent {
        let have = held.get(view).cloned().unwrap_or_default();
        assert!(
            notarized.is_subset(&have.0) && finalized.is_subset(&have.1) && (!nullified || have.2),
            "replay lost a vote member {node} sent in view {view}"
        );
        checked += 1;
    }
    assert!(checked > 0, "no sent vote to check");
}

/// How many blobs differ between two images of a partition.
fn changed(a: &Blobs, b: &Blobs) -> usize {
    let names: BTreeSet<&Vec<u8>> = a.iter().chain(b).map(|(n, _)| n).collect();
    let find =
        |set: &Blobs, name: &Vec<u8>| set.iter().find(|(n, _)| n == name).map(|(_, x)| x.clone());
    names
        .into_iter()
        .filter(|n| find(a, n) != find(b, n))
        .count()
}

/// Starts each member of `order` after its wait, then waits for each one's first vote in a view
/// past its latest in `before`: a new vote, not a journaled one sent again. Returns each
/// member's time from the start of its start to that send, timed at the vote tap; zero for
/// members not in `order`.
async fn restart(sim: &mut Sim, order: &[(usize, Duration)], before: &[View]) -> Vec<Duration> {
    let clock = sim.context.child("s5_clock");
    sim.ledger
        .set_clock(Some(Box::new(move || clock.current())));
    let origin = sim.context.current();
    let mut started = [None; N];
    let mut due = Duration::ZERO;
    for &(i, wait) in order {
        due += wait;
        let at = origin + due;
        if let Ok(left) = at.duration_since(sim.context.current()) {
            sim.context.sleep(left).await;
        }
        started[i] = Some(sim.context.current());
        sim.start(i).await;
    }
    let first = |sim: &Sim, i: usize| sim.ledger.first_sent_after(i, before[i]);
    sim.wait(
        Duration::from_secs(120),
        "every member votes again",
        |sim| (0..N).all(|i| started[i].is_none() || first(sim, i).is_some()),
    )
    .await;
    sim.ledger.set_clock(None);
    (0..N)
        .map(|i| match (started[i], first(sim, i)) {
            (Some(s), Some(f)) => f.duration_since(s).unwrap_or_default(),
            _ => Duration::ZERO,
        })
        .collect()
}

/// Waits until some member finalizes past `finalized` and every member has finalized
/// `MORE_VIEWS` view numbers past `voted`, then runs the harness's checks.
async fn finish(sim: &mut Sim, finalized: View, voted: View) {
    let all: Vec<usize> = (0..N).collect();
    sim.wait(
        Duration::from_secs(120),
        "finality resumes past the loss",
        |sim| all.iter().any(|&i| sim.last_finalized(i) > finalized),
    )
    .await;
    sim.finalized(&all, View::new(voted.get() + MORE_VIEWS))
        .await;
    sim.check(&[]);
}

/// The victim's synced journal at `point`, from a run identical up to the halt, with where that
/// run stood at the halt.
fn journal_at(seed: u64, victim: usize, point: &'static str) -> (Blobs, Stand) {
    runner(seed, Duration::from_secs(600)).start(|context| async move {
        let sim = committee(context, seed).await;
        let stand = halt_at(&sim, victim, point).await;
        (durable(&sim, &journal(victim)).await, stand)
    })
}

/// Makes the halted victim's storage what a power cut at `point` leaves, torn as `tear`, and
/// checks it byte for byte. `other` is its synced journal at the point's counterpart.
async fn cut_power(
    sim: &Sim,
    victim: usize,
    point: &'static str,
    tear: Tear,
    other: Option<Blobs>,
) {
    let synced = durable(sim, &journal(victim)).await;
    match (point, other) {
        ("journal-sync-before", Some(synced_by_now)) => {
            assert_ne!(
                synced_by_now, synced,
                "the halted sync had nothing to write"
            );
            let left = torn_blobs(&synced, &synced_by_now, tear);
            if tear != Tear::Lost {
                assert!(left != synced && left != synced_by_now, "not a proper tear");
            }
            install(sim, &journal(victim), &left).await;
            assert_eq!(durable(sim, &journal(victim)).await, left);
            // The sync changed one section. Replay keeps every durable entry, and every vote
            // sent, and nothing of the torn write, whose one entry the sync would have added.
            assert_eq!(
                changed(&synced, &synced_by_now),
                1,
                "the sync changed other sections"
            );
            let old = replayed(sim, &synced).await;
            let full = replayed(sim, &synced_by_now).await;
            let cut = replayed(sim, &left).await;
            assert!(
                full.len() > old.len() && full.starts_with(&old),
                "the sync added nothing"
            );
            assert_holds_sent(sim, victim, &old, &synced);
            assert_eq!(cut, old, "replay lost a durable entry or kept a torn one");
            eprintln!(
                "  journal entries replayed: {} durable and after the tear, {} had it synced",
                old.len(),
                full.len()
            );
        }
        ("journal-sync-after", Some(before_sync)) => {
            assert_eq!(
                changed(&before_sync, &synced),
                1,
                "the sync changed other sections"
            );
            let old = replayed(sim, &before_sync).await;
            let now = replayed(sim, &synced).await;
            assert_holds_sent(sim, victim, &now, &synced);
            assert!(
                now.len() > old.len() && now.starts_with(&old),
                "the sync added nothing"
            );
        }
        _ => {
            let (node, at, payload) = sim.ledger.take_halted_block().expect("the block in flight");
            assert_eq!((node, at), (victim, point));
            let name = payload.as_ref().to_vec();
            let stored = durable(sim, &blocks(victim)).await;
            let held = stored
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, b)| b.clone());
            if point == "block-sync-after" {
                assert_eq!(held, Some(name), "the synced block did not survive");
                return;
            }
            assert!(
                held.unwrap_or_default().is_empty(),
                "an unsynced block is durable"
            );
            let mut left: Blobs = stored.into_iter().filter(|(n, _)| *n != name).collect();
            let block = torn(&[], &name, tear);
            if tear != Tear::Lost {
                assert!(!block.is_empty() && block != name, "not a proper tear");
            }
            left.push((name, block));
            install(sim, &blocks(victim), &left).await;
            assert_eq!(durable(sim, &blocks(victim)).await, {
                left.sort();
                left
            });
        }
    }
}

/// One P1 case: `victim` halts at `point` and loses power alone, its write in flight torn as
/// `tear`, then rejoins peers that ran on. Returns its time from restart to its first vote.
fn alone(seed: u64, victim: usize, point: &'static str, tear: Tear) -> Duration {
    let other = match point {
        "journal-sync-before" => Some(journal_at(seed, victim, "journal-sync-after")),
        "journal-sync-after" => Some(journal_at(seed, victim, "journal-sync-before")),
        _ => None,
    };
    runner(seed, Duration::from_secs(900)).start(|context| async move {
        let mut sim = committee(context, seed).await;
        let stand = halt_at(&sim, victim, point).await;
        let other = other.map(|(blobs, there)| {
            assert!(
                there == stand,
                "the counterpart run diverged before the halt"
            );
            blobs
        });
        sim.kill(victim).await;
        cut_power(&sim, victim, point, tear, other).await;
        let whole = whole_blocks(&sim, victim).await;
        sim.ledger.replace_synced(victim, whole);

        let others: Vec<usize> = (0..N).filter(|&i| i != victim).collect();
        let finalized = others.iter().map(|&i| sim.last_finalized(i)).max();
        sim.wait(Duration::from_secs(30), "the others finalize", |sim| {
            others.iter().map(|&i| sim.last_finalized(i)).max() > finalized
        })
        .await;
        let mut before: Vec<View> = (0..N).map(|i| sim.voted_view(i)).collect();
        let voted = before.iter().max().copied().unwrap_or_default();
        before[victim] = before[victim].max(journaled_view(&sim, victim).await);
        let finalized = others.iter().map(|&i| sim.last_finalized(i)).max();
        let times = restart(&mut sim, &[(victim, Duration::ZERO)], &before).await;
        finish(&mut sim, finalized.unwrap_or_default(), voted).await;
        times[victim]
    })
}

/// P1: T1 by one member's power loss at every flush point before M1, with every tear where a
/// write is in flight.
#[test]
fn s5_power_loss_at_every_flush_point() {
    let all = [Tear::Lost, Tear::Prefix, Tear::Subset];
    let cases: [(&str, &[Tear]); 5] = [
        ("journal-sync-before", &all),
        ("journal-sync-after", &[Tear::Lost]),
        ("block-write-before", &[Tear::Lost]),
        ("block-write-after", &all),
        ("block-sync-after", &[Tear::Lost]),
    ];
    for (p, (point, tears)) in cases.into_iter().enumerate() {
        for (t, &tear) in tears.iter().enumerate() {
            let seed = 500 + 10 * p as u64 + t as u64;
            let victim = StdRng::seed_from_u64(seed).random_range(0..N);
            let revote = l3::with_l3(true, || alone(seed, victim, point, tear));
            eprintln!(
                "P1: member {victim} alone at {point}, {tear:?}: safe restart; voted again \
                 {revote:?} after its start, within {REVOTE:?}: {}",
                revote <= REVOTE
            );
        }
    }
}

/// How the committee comes back after P2's loss.
#[derive(Clone, Copy, Debug)]
enum Restart {
    Together,
    /// One by one in random order, each after a random wait, all within 10 s.
    Staggered,
}

/// The faults of the run before P2's loss: every write succeeds, and the crash keeps the
/// unsynced bytes this mode selects (CW fixes the policy as each write is issued).
fn faults(tear: Tear) -> FaultConfig {
    let (mode, retention_rate) = match tear {
        Tear::Lost => return FaultConfig::default(),
        Tear::Prefix => (PartialWriteMode::Prefix, probability!(0.99)),
        Tear::Subset => (PartialWriteMode::Subset, probability!(0.5)),
    };
    FaultConfig {
        write_rate: Some(WriteConfig {
            failure_rate: probability!(0.0),
            retention_rate,
            mode,
        }),
        ..FaultConfig::default()
    }
}

/// Where P2's first run left the chain.
struct Before {
    ledger: Ledger,
    finalized: View,
    voted: View,
}

/// The run before P2's loss, which comes `after` view 5.
fn until_loss(seed: u64, tear: Tear, after: Duration) -> (Before, deterministic::Checkpoint) {
    runner(seed, Duration::from_secs(600)).start_and_recover(|context| async move {
        *context.storage_fault_config().write() = faults(tear);
        let sim = committee(context, seed).await;
        sim.context.sleep(after).await;
        // Read every parent the relay has seen before the run ends.
        sim.ledger.parents();
        Before {
            ledger: sim.ledger.clone(),
            finalized: (0..N)
                .map(|i| sim.last_finalized(i))
                .max()
                .unwrap_or_default(),
            voted: (0..N).map(|i| sim.voted_view(i)).max().unwrap_or_default(),
        }
    })
}

/// The run after P2's loss: each member's synced blocks reset to what survived, then a restart
/// in `order`. Returns each member's time from its start to its first vote.
fn after_loss(
    seed: u64,
    before: Before,
    order: Vec<(usize, Duration)>,
    checkpoint: deterministic::Checkpoint,
) -> Vec<Duration> {
    deterministic::Runner::from(checkpoint).start(|context| async move {
        *context.storage_fault_config().write() = FaultConfig::default();
        let mut sim = Sim::new(context, Validators::equal(N), Home::healthy(seed)).await;
        sim.ledger = before.ledger;
        sim.ledger.observe_relay(&sim.relay);
        sim.certify_delay = Duration::from_millis(30);
        sim.write_buffer = WRITE_BUFFER;
        for i in 0..N {
            let whole = whole_blocks(&sim, i).await;
            sim.ledger.replace_synced(i, whole);
        }
        let mut prior: Vec<View> = (0..N).map(|i| sim.voted_view(i)).collect();
        for (i, view) in prior.iter_mut().enumerate() {
            *view = (*view).max(journaled_view(&sim, i).await);
        }
        let times = restart(&mut sim, &order, &prior).await;
        finish(&mut sim, before.finalized, before.voted).await;
        times
    })
}

/// P2: T4, the whole committee loses power at a random moment and restarts together or one by
/// one, with every tear.
#[test]
fn s5_whole_committee_power_loss() {
    for (r, kind) in [Restart::Together, Restart::Staggered]
        .into_iter()
        .enumerate()
    {
        for (t, tear) in [Tear::Lost, Tear::Prefix, Tear::Subset]
            .into_iter()
            .enumerate()
        {
            let seed = 600 + 10 * r as u64 + t as u64;
            let mut rng = StdRng::seed_from_u64(seed);
            let after = Duration::from_millis(rng.random_range(0..30_000));
            let mut members: Vec<usize> = (0..N).collect();
            members.shuffle(&mut rng);
            let order: Vec<(usize, Duration)> = members
                .into_iter()
                .map(|i| match kind {
                    Restart::Together => (i, Duration::ZERO),
                    Restart::Staggered => (
                        i,
                        Duration::from_millis(rng.random_range(0..=10_000 / N as u64)),
                    ),
                })
                .collect();
            let times = l3::with_l3(true, || {
                let (before, checkpoint) = until_loss(seed, tear, after);
                after_loss(seed, before, order, checkpoint)
            });
            let within = times.iter().filter(|t| **t <= REVOTE).count();
            eprintln!(
                "P2: power loss {after:?} after view 5, {tear:?}, restart {kind:?}: each member \
                 voted again after its start in {times:?}; {within} of {N} within {REVOTE:?}"
            );
        }
    }
}
