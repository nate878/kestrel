//! Signer spec, S5 part 1 (decision 0032): power loss in the simulation.
//!
//! P1 runs T1 by power loss. For each flush point that exists before M1 (the vote journal's
//! sync and the block store's), a member halts there and the whole committee then loses power.
//! P2 runs T4: the whole committee loses power at a random moment, then restarts all together
//! or one by one.
//!
//! A power loss is the deterministic runtime's crash. The first run ends, and every write not
//! yet synced is lost, kept as a prefix, or kept as a random subset of its bytes. A second run
//! restarts from that storage. The ledger of released votes spans both runs, so the
//! harness's checks compare a vote released before the loss with one released after it.

use std::num::NonZeroUsize;
use std::time::Duration;

use commonware_consensus::simplex::kestrel_test;
use commonware_consensus::types::View;
use commonware_runtime::deterministic::{self, FaultConfig, PartialWriteMode, WriteConfig};
use commonware_runtime::{Clock as _, Runner as _};
use commonware_utils::{NZUsize, probability};
use rand::{RngExt as _, SeedableRng as _, rngs::StdRng, seq::SliceRandom as _};

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::l3;
use crate::ledger::Ledger;
use crate::network::Home;

const N: usize = 7;

/// Every flush point before M1: H5's, around the vote journal's sync, and the block store's.
const POINTS: [&str; 5] = [
    "journal-sync-before",
    "journal-sync-after",
    "block-write-before",
    "block-write-after",
    "block-sync-after",
];

/// Views run after the restart.
const MORE_VIEWS: u64 = 100;

/// The voter journal's write buffer: smaller than a vote, so each append reaches storage before
/// its sync, where a power loss can tear it.
const WRITE_BUFFER: NonZeroUsize = NZUsize!(64);

/// What a power loss leaves of a write that was not yet synced.
#[derive(Clone, Copy, Debug)]
enum Tear {
    Lost,
    Prefix,
    Subset,
}

const TEARS: [Tear; 3] = [Tear::Lost, Tear::Prefix, Tear::Subset];

impl Tear {
    /// The storage faults of the run before the loss: every write succeeds, and a crash keeps
    /// the unsynced bytes this mode selects (CW fixes the policy as each write is issued).
    fn faults(self) -> FaultConfig {
        // A prefix keeps each next byte with 0.99, so about 100 bytes of a vote's append; a
        // subset keeps each byte with 0.5.
        let (mode, retention_rate) = match self {
            Self::Lost => return FaultConfig::default(),
            Self::Prefix => (PartialWriteMode::Prefix, probability!(0.99)),
            Self::Subset => (PartialWriteMode::Subset, probability!(0.5)),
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
}

/// How the committee comes back.
#[derive(Clone, Copy, Debug)]
enum Restart {
    Together,
    /// One by one in random order, each after a random wait, all within 10 s.
    Staggered,
}

/// A member's voter journal, blob by blob.
type Journal = Vec<(Vec<u8>, Vec<u8>)>;

/// Where the first run left the chain.
struct Before {
    ledger: Ledger,
    /// The halted member, its point, the tear, and its voter journal's synced contents as the
    /// power went.
    victim: Option<(usize, &'static str, Tear, Journal)>,
    /// The highest view any member finalized.
    finalized: View,
    /// The highest view any member voted in.
    voted: View,
}

/// The first run, ended by a power loss: when `point` is set, member `victim` halts there
/// first; otherwise the loss comes `after` the committee finalized view 5.
fn first_run(
    seed: u64,
    tear: Tear,
    halt: Option<(usize, &'static str)>,
    after: Duration,
) -> (Before, deterministic::Checkpoint) {
    runner(seed, Duration::from_secs(600)).start_and_recover(|context| async move {
        *context.storage_fault_config().write() = tear.faults();
        let mut sim = Sim::new(context, Validators::equal(N), Home::healthy(seed)).await;
        sim.certify_delay = Duration::from_millis(30);
        sim.write_buffer = WRITE_BUFFER;
        sim.start_all().await;
        let all: Vec<usize> = (0..N).collect();
        sim.finalized(&all, View::new(5)).await;
        let mut victim = None;
        if let Some((member, point)) = halt {
            kestrel_test::arm(l3::signer(member), point);
            sim.wait(
                Duration::from_secs(60),
                "the victim reaches its flush point",
                |_| kestrel_test::take_halted() == Some((l3::signer(member), point)),
            )
            .await;
            victim = Some((member, point, tear, sim.snapshot_journal(member).await));
        } else {
            sim.context.sleep(after).await;
        }
        // Read every parent the relay has seen before the run ends.
        sim.ledger.parents();
        Before {
            ledger: sim.ledger.clone(),
            victim,
            finalized: all
                .iter()
                .map(|&i| sim.last_finalized(i))
                .max()
                .unwrap_or_default(),
            voted: all
                .iter()
                .map(|&i| sim.voted_view(i))
                .max()
                .unwrap_or_default(),
        }
    })
}

/// The second run, from the storage the loss left: the committee restarts, finality resumes
/// past `before`, every member runs `MORE_VIEWS` more views, and the harness's checks hold
/// across both runs. Returns each member's time from its start to its first vote.
fn second_run(
    seed: u64,
    before: Before,
    restart: Restart,
    checkpoint: deterministic::Checkpoint,
) -> Vec<Duration> {
    deterministic::Runner::from(checkpoint).start(|context| async move {
        *context.storage_fault_config().write() = FaultConfig::default();
        let mut rng = StdRng::seed_from_u64(seed);
        let mut sim = Sim::new(context, Validators::equal(N), Home::healthy(seed)).await;
        sim.ledger = before.ledger;
        sim.ledger.observe_relay(&sim.relay);
        sim.certify_delay = Duration::from_millis(30);
        sim.write_buffer = WRITE_BUFFER;
        let voted_before: Vec<u64> = (0..N).map(|i| sim.ledger.released_by(i)).collect();

        // The loss hit the victim's journal as it should. Halted before its sync, the append
        // reached storage unsynced: it is lost, or a torn part of it is kept past the synced
        // contents. Halted after its sync, the journal is exactly what was synced.
        if let Some((victim, point, tear, synced)) = &before.victim {
            let after = sim.snapshot_journal(*victim).await;
            match (*point, tear) {
                ("journal-sync-before", Tear::Prefix | Tear::Subset) => {
                    assert_ne!(
                        &after, synced,
                        "no torn bytes of the unsynced append were kept"
                    );
                }
                ("journal-sync-before" | "journal-sync-after", _) => {
                    assert_eq!(&after, synced, "the journal is not what was synced");
                }
                _ => {}
            }
        }

        let mut order: Vec<usize> = (0..N).collect();
        order.shuffle(&mut rng);
        let mut started = [sim.context.current(); N];
        for &i in &order {
            if let Restart::Staggered = restart {
                let wait = rng.random_range(0..=10_000 / N as u64);
                sim.context.sleep(Duration::from_millis(wait)).await;
            }
            started[i] = sim.context.current();
            sim.start(i).await;
        }

        // Each member votes again; the time from its start to its first vote is reported
        // against the design's 10 s.
        let step = Duration::from_millis(100);
        let mut first = [None; N];
        let mut waited = Duration::ZERO;
        while first.iter().any(Option::is_none) {
            assert!(
                waited < Duration::from_secs(120),
                "a member never voted again"
            );
            for (i, slot) in first.iter_mut().enumerate() {
                if slot.is_none() && sim.ledger.released_by(i) > voted_before[i] {
                    *slot = Some(sim.context.current());
                }
            }
            sim.context.sleep(step).await;
            waited += step;
        }

        let all: Vec<usize> = (0..N).collect();
        sim.wait(
            Duration::from_secs(120),
            "finality resumes past the loss",
            |sim| {
                all.iter()
                    .any(|&i| sim.last_finalized(i) > before.finalized)
            },
        )
        .await;
        sim.finalized(&all, View::new(before.voted.get() + MORE_VIEWS))
            .await;
        sim.check(&[]);
        started
            .iter()
            .zip(first)
            .map(|(s, f)| {
                f.and_then(|f| f.duration_since(*s).ok())
                    .unwrap_or_default()
            })
            .collect()
    })
}

/// P1: T1 by power loss at every flush point, with every tear.
#[test]
fn s5_power_loss_at_every_flush_point() {
    for (p, point) in POINTS.into_iter().enumerate() {
        for (t, tear) in TEARS.into_iter().enumerate() {
            let seed = 500 + 10 * p as u64 + t as u64;
            let victim = StdRng::seed_from_u64(seed).random_range(0..N);
            l3::with_l3(true, || {
                let (before, checkpoint) =
                    first_run(seed, tear, Some((victim, point)), Duration::ZERO);
                second_run(seed, before, Restart::Together, checkpoint);
            });
            eprintln!("P1: power loss with member {victim} at {point}, {tear:?}: safe restart");
        }
    }
}

/// P2: T4, the whole committee loses power at a random moment and restarts together or one by
/// one, with every tear.
#[test]
fn s5_whole_committee_power_loss() {
    for (r, restart) in [Restart::Together, Restart::Staggered]
        .into_iter()
        .enumerate()
    {
        for (t, tear) in TEARS.into_iter().enumerate() {
            let seed = 600 + 10 * r as u64 + t as u64;
            let after = Duration::from_millis(StdRng::seed_from_u64(seed).random_range(0..30_000));
            let times = l3::with_l3(true, || {
                let (before, checkpoint) = first_run(seed, tear, None, after);
                second_run(seed, before, restart, checkpoint)
            });
            let slowest = times.iter().max().copied().unwrap_or_default();
            eprintln!(
                "P2: power loss {after:?} after view 5, {tear:?}, restart {restart:?}: every \
                 member voted again within {slowest:?} of its start"
            );
        }
    }
}
