//! T13 (R1–R3): conflicting own votes in a member's voter journal. Above the configured replay
//! floor, the member stops at replay, before it votes, and the rest keep finalizing. Exactly at
//! and below the floor, replay skips the pair: startup completes, the member votes in later
//! views, and the pair produces no replay reports.

use std::time::Duration;

use commonware_consensus::simplex::types::Artifact;
use commonware_consensus::types::View;
use commonware_runtime::{Clock as _, Runner as _, Supervisor as _};

use crate::capture::{self, Panic};
use crate::committee::Validators;
use crate::forge;
use crate::harness::{EPOCH, Sim, runner_catching};
use crate::network::Home;

/// The member whose journal is planted.
const X: usize = 3;
const OTHERS: [usize; 6] = [0, 1, 2, 4, 5, 6];

#[derive(Clone, Copy)]
enum Kind {
    Notarize,
    Finalize,
}

/// X's own votes of `kind` for proposals `tags` at `view`, in that order.
fn own_votes(
    validators: &Validators,
    kind: Kind,
    view: u64,
    tags: &[&[u8]],
) -> Vec<Artifact<kestrel_consensus::scheme::Scheme, crate::ledger::D>> {
    tags.iter()
        .map(|tag| {
            let proposal = forge::proposal(EPOCH, view, view - 1, tag);
            match kind {
                Kind::Notarize => Artifact::Notarize(forge::notarize(validators, X, &proposal)),
                Kind::Finalize => Artifact::Finalize(forge::finalize(validators, X, &proposal)),
            }
        })
        .collect()
}

struct Outcome {
    /// X's engine ended within the run.
    x_stopped: bool,
    /// Every panic in the run.
    panics: Vec<Panic>,
    /// Views in which X released a vote.
    x_voted: Vec<View>,
    /// X's reporter recorded its own vote at the planted view.
    x_reported_planted: bool,
}

/// Plants `tags` at `view` in X's journal, starts every member from `floor_view` (genesis when
/// `None`), and runs until the others finalize view 25.
fn run(
    kind: Kind,
    view: u64,
    tags: &'static [&'static [u8]],
    floor_view: Option<u64>,
    seed: u64,
) -> Outcome {
    let (mut outcome, panics) = capture::panics_during(|| {
        runner_catching(seed, Duration::from_secs(300)).start(|context| async move {
            let validators = Validators::equal(7);
            let planted = own_votes(&validators, kind, view, tags);
            let floor = floor_view.map(|f| {
                let proposal = forge::proposal(EPOCH, f, f - 1, b"floor");
                forge::finalization(&validators, 0..7, &proposal)
            });
            forge::plant(&context, &validators, X, EPOCH, &planted).await;

            let mut sim = Sim::new(context.child("sim"), validators, Home::healthy(seed)).await;
            sim.floor = floor;
            sim.start_all().await;
            sim.finalized(&OTHERS, View::new(25)).await;

            // X is checked here; `check` then requires every other node to be running.
            let mut node = sim.nodes[X].take().expect("X started");
            let x_reporter = node.reporter.clone();
            let x_stopped = node.stopped();
            let x_key = sim.validators.keys[X].clone();
            let planted = View::new(view);
            let x_reported_planted =
                x_reporter
                    .notarizes
                    .lock()
                    .get(&planted)
                    .is_some_and(|by_payload| {
                        by_payload.values().any(|signers| signers.contains(&x_key))
                    })
                    || x_reporter
                        .finalizes
                        .lock()
                        .get(&planted)
                        .is_some_and(|by_payload| {
                            by_payload.values().any(|signers| signers.contains(&x_key))
                        });
            sim.check(&[X]);
            Outcome {
                x_stopped,
                panics: Vec::new(),
                x_voted: sim.ledger.views_voted(X),
                x_reported_planted,
            }
        })
    });
    outcome.panics = panics;
    outcome
}

const AB: &[&[u8]] = &[b"A", b"B"];
const BA: &[&[u8]] = &[b"B", b"A"];

/// The voter's replay check raised the run's only panic, with Patch 4's message for `kind`
/// (`simplex/actors/voter/round.rs`): X stopped for that reason and no other.
fn assert_stops(outcome: &Outcome, kind: Kind) {
    assert!(
        outcome.x_stopped,
        "X kept running on a journal with conflicting own votes"
    );
    let message = match kind {
        Kind::Notarize => "replayed notarize conflicts with local notarize",
        Kind::Finalize => "replayed finalize conflicts with local finalize",
    };
    let [
        Panic {
            file,
            message: raised,
        },
    ] = outcome.panics.as_slice()
    else {
        unreachable!("expected exactly one panic: {:?}", outcome.panics);
    };
    assert!(
        file.ends_with("commonware-consensus/src/simplex/actors/voter/round.rs")
            && raised == message,
        "X stopped for another reason: {:?}",
        outcome.panics
    );
    assert!(
        outcome.x_voted.is_empty(),
        "X voted before stopping: {:?}",
        outcome.x_voted
    );
    // Replay reports the first vote of the pair before it reaches the second (spec "Replay"),
    // which shows the floor cases' "never reported" check can fail.
    assert!(
        outcome.x_reported_planted,
        "the first planted vote was not replayed"
    );
}

#[test]
fn t13_conflicting_notarizes_stop_member() {
    for (tags, seed) in [(AB, 131), (BA, 132)] {
        assert_stops(&run(Kind::Notarize, 3, tags, None, seed), Kind::Notarize);
    }
}

#[test]
fn t13_conflicting_finalizes_stop_member() {
    for (tags, seed) in [(AB, 133), (BA, 134)] {
        assert_stops(&run(Kind::Finalize, 3, tags, None, seed), Kind::Finalize);
    }
}

/// Control: the same own vote journaled twice is not a conflict. X runs alone on a consistent
/// journal (for finalize: its notarize, the notarization and its certification first), starts,
/// and votes in a later view.
#[test]
fn t13_same_own_vote_twice_runs() {
    for (kind, seed) in [(Kind::Notarize, 135), (Kind::Finalize, 136)] {
        runner_catching(seed, Duration::from_secs(120)).start(|context| async move {
            let validators = Validators::equal(7);
            let proposal = forge::proposal(EPOCH, 3, 2, b"A");
            let notarize = Artifact::Notarize(forge::notarize(&validators, X, &proposal));
            let planted = match kind {
                Kind::Notarize => vec![notarize.clone(), notarize],
                Kind::Finalize => {
                    let finalize = Artifact::Finalize(forge::finalize(&validators, X, &proposal));
                    vec![
                        notarize,
                        Artifact::Notarization(forge::notarization(&validators, 0..7, &proposal)),
                        Artifact::Certification(proposal.round, true),
                        finalize.clone(),
                        finalize,
                    ]
                }
            };
            forge::plant(&context, &validators, X, EPOCH, &planted).await;
            let mut sim = Sim::new(context.child("sim"), validators, Home::healthy(seed)).await;
            sim.start(X).await;
            while sim.ledger.views_voted(X).is_empty() {
                context.sleep(Duration::from_millis(100)).await;
            }
            let mut node = sim.nodes[X].take().expect("X started");
            assert!(!node.stopped(), "X stopped on a journal without a conflict");
        });
    }
}

/// R3: a conflicting pair exactly at the replay floor (view 5) and below it (view 4) is
/// skipped: startup completes, X votes above the floor, and the pair is never reported.
#[test]
fn t13_conflicts_at_and_below_floor_are_skipped() {
    for kind in [Kind::Notarize, Kind::Finalize] {
        for (view, seed) in [(5, 137), (4, 138)] {
            let outcome = run(kind, view, AB, Some(5), seed);
            assert!(
                !outcome.x_stopped && outcome.panics.is_empty(),
                "X stopped on a pair at view {view}, at or below the floor: {:?}",
                outcome.panics
            );
            assert!(
                outcome.x_voted.iter().any(|v| *v > View::new(5)),
                "X never voted above the floor"
            );
            assert!(
                !outcome.x_reported_planted,
                "the pair at view {view} was replayed and reported"
            );
        }
    }
}
