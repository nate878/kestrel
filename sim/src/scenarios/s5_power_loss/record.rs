//! P1 at the signer record's flush points (M1 PR 6g; signer spec P1, T1): both syncs of each
//! record write a running validator makes, K3 (its first vote), K5 (a retirement at start) and
//! K6 (provisioning's new key). The victim halts at the sync (`coded/crash.rs`), is killed, and
//! loses power alone: its record becomes the durable image, with the copy being written torn as
//! `Tear` leaves it (before) or as the sync left it (after). n = 4 on the real node, idle.
//!
//! Each case's outcome follows from CW `Metadata` reading the newer valid copy: the record is
//! the one before the write or the one after it, never a mix. So the victim starts and votes
//! (K3, and K6 once its first sync landed), stays retired (K5: K1 retires the key again, or
//! finishes the interrupted retirement), or stops with `Missing` (K6 before its first sync
//! landed: the provisioning is redone, network D2, and it then votes). Pass bar: P1's, with the
//! victim excluded where it is retired: no conflicting released vote and no finalize before its
//! block was durable, and every voting member finalizes a view `MORE_VIEWS` past the latest vote
//! when the victim rejoins.

use std::time::Duration;

use commonware_consensus::types::View;
use commonware_runtime::{Blob as _, Clock as _, Runner as _, Spawner as _, Storage as _};
use commonware_runtime::{Supervisor as _, WriteOptions};
use kestrel_signer::{PARTITION, Record};

use super::MORE_VIEWS;
use super::storage::{Blobs, Tear, torn};
use crate::coded::crash::{At, applied};
use crate::coded::node::provision_record;
use crate::coded::ns;
use crate::coded::run::{Began, Coded};
use crate::harness::runner;
use crate::scenarios::m1_signer::{
    binding, chain, committee, finish, halted, journal, ns as member_ns, voted, votes_past,
};

const VICTIM: usize = 2;

/// The record write a case halts in.
#[derive(Clone, Copy, Debug)]
pub(super) enum Write {
    K3,
    K5,
    K6,
}

/// The victim's record partition, as the runtime names it.
fn partition() -> String {
    format!("{}{PARTITION}", ns::prefix(VICTIM))
}

/// The record's durable copies.
fn durable(sim: &Coded) -> Blobs {
    ["left", "right"]
        .iter()
        .filter_map(|name| {
            let bytes = sim.context.logical_blob(&partition(), name.as_bytes())?;
            Some((name.as_bytes().to_vec(), bytes))
        })
        .collect()
}

/// Replaces the stopped victim's record with `blobs`, each written and synced.
async fn install(sim: &Coded, blobs: &Blobs) {
    let _ = sim.context.remove(&partition(), None).await;
    for (name, bytes) in blobs {
        let (blob, _) = sim
            .context
            .open(&partition(), name)
            .await
            .expect("open a copy");
        blob.write_at(0, bytes.clone(), WriteOptions::default())
            .await
            .expect("write a copy");
        blob.sync().await.expect("sync a copy");
    }
}

/// The killed victim's power cut: its record is the durable image, with the halted sync's copy
/// torn as `tear` leaves its writes when the halt came before the sync.
async fn cut_power(sim: &Coded, tear: Tear) {
    let halt = sim.members[VICTIM].crash.halted().expect("a halt");
    let mut blobs = durable(sim);
    if halt.at == At::Before {
        let (_, old) = blobs
            .iter_mut()
            .find(|(name, _)| *name == halt.copy)
            .expect("the halted copy exists");
        let new = applied(old, &halt.writes);
        assert_ne!(*old, new, "the halted sync had nothing to write");
        let left = torn(old, &new, tear);
        if tear != Tear::Lost {
            assert!(left != *old && left != new, "not a proper tear");
        }
        *old = left;
    }
    install(sim, &blobs).await;
    assert_eq!(durable(sim), blobs);
}

/// The latest view member `i` finalized.
fn finalized(sim: &Coded, i: usize) -> View {
    sim.ledger
        .finalized()
        .into_iter()
        .filter(|(node, _, _)| *node == i)
        .map(|(_, view, _)| view)
        .max()
        .unwrap_or_default()
}

/// The latest view anyone voted in.
fn voted_view(sim: &Coded) -> View {
    (0..sim.validators.n())
        .flat_map(|i| sim.ledger.views_voted(i))
        .max()
        .unwrap_or_default()
}

/// Waits until each of `members` finalized a view `MORE_VIEWS` past `voted`.
async fn finalize_past(sim: &Coded, members: &[usize], voted: View) {
    let target = View::new(voted.get() + MORE_VIEWS);
    let mut waited = Duration::ZERO;
    while members.iter().any(|&i| finalized(sim, i) < target) {
        assert!(
            waited < Duration::from_secs(120),
            "not every member finalized view {target}"
        );
        sim.context.sleep(Duration::from_millis(100)).await;
        waited += Duration::from_millis(100);
    }
}

/// How the victim came back.
#[derive(Debug, PartialEq)]
enum Outcome {
    Votes,
    Retired,
    Missing,
}

/// One case: the victim halts at `at` around sync `nth` of `write`, loses power with the write
/// torn as `tear`, and rejoins. Returns how it came back.
fn case(write: Write, nth: usize, at: At, tear: Tear, seed: u64) -> String {
    runner(seed, Duration::from_secs(600)).start(|context| async move {
        let mut sim = committee(context, seed).await;
        let crash = sim.members[VICTIM].crash.clone();
        match write {
            Write::K3 => {
                crash.arm(at, nth);
                sim.start_all().await;
                halted(&sim, VICTIM).await;
                sim.kill(VICTIM).await;
            }
            Write::K5 => {
                sim.start_all().await;
                votes_past(&sim, VICTIM, 4, "before the retirement").await;
                sim.kill(VICTIM).await;
                assert_eq!(binding(&sim, VICTIM).await, voted(&sim, true));
                let ns = member_ns(&sim, VICTIM);
                ns.remove(&journal(&sim), None)
                    .await
                    .expect("lose the journal");
                crash.arm(at, nth);
                let began = sim.start_or_halt(VICTIM).await;
                assert!(matches!(began, Began::Halted), "{began:?}");
            }
            Write::K6 => {
                let ns = member_ns(&sim, VICTIM);
                ns.remove(PARTITION, None)
                    .await
                    .expect("unprovision the record");
                let mut record = Record::create(ns.child("record"))
                    .await
                    .expect("create the record");
                *ns.draw().lock() = sim.validators.signing_key(VICTIM).to_bytes().to_vec();
                crash.arm(at, nth);
                let chain = chain(&sim);
                let task = sim.context.child("k6").spawn(move |_| async move {
                    let _ = record.new_key(chain).await;
                });
                halted(&sim, VICTIM).await;
                task.abort();
                let _ = task.await;
                sim.start_all_but(VICTIM).await;
            }
        }
        cut_power(&sim, tear).await;
        let sent = sim.ledger.released_by(VICTIM);
        let voted = voted_view(&sim);
        let outcome = match sim.try_start(VICTIM).await {
            Ok(()) => Outcome::Votes,
            Err(stop) if stop.contains("Consensus key retired") => Outcome::Retired,
            Err(stop) if stop.contains("the signer record is missing") => Outcome::Missing,
            Err(stop) => unreachable!("{write:?} {nth} {at:?} {tear:?}: {stop}"),
        };
        let expected = match (write, nth, at, tear) {
            (Write::K5, ..) => Outcome::Retired,
            (Write::K6, 1, At::Before, _) => Outcome::Missing,
            _ => Outcome::Votes,
        };
        assert_eq!(outcome, expected, "{write:?} sync {nth} {at:?} {tear:?}");
        let mut voting: Vec<usize> = (0..sim.validators.n()).filter(|&i| i != VICTIM).collect();
        match outcome {
            Outcome::Votes => voting.push(VICTIM),
            Outcome::Retired => {
                // Retired for good: the next start exits again.
                let again = sim
                    .try_start(VICTIM)
                    .await
                    .expect_err("the key starts again");
                assert!(again.contains("Consensus key retired"), "{again}");
            }
            Outcome::Missing => {
                // Provisioning is redone (network D2), then the victim votes.
                let ns = member_ns(&sim, VICTIM);
                ns.remove(PARTITION, None)
                    .await
                    .expect("remove the staging record");
                provision_record(&ns, &sim.validators, VICTIM, &sim.genesis)
                    .await
                    .expect("provision again");
                sim.start(VICTIM).await;
                voting.push(VICTIM);
            }
        }
        if voting.contains(&VICTIM) {
            votes_past(&sim, VICTIM, sent, "after the power cut").await;
        }
        finalize_past(&sim, &voting, voted).await;
        if outcome == Outcome::Retired {
            assert_eq!(sim.ledger.released_by(VICTIM), sent, "a retired key voted");
        }
        finish(&mut sim).await;
        format!("{outcome:?}")
    })
}

/// P1 at the record's flush points: both syncs of K3, K5 and K6, before (each tear) and after.
pub(super) fn record_flush_points() {
    let all = [Tear::Lost, Tear::Prefix, Tear::Subset];
    let mut seed = 700;
    for write in [Write::K3, Write::K5, Write::K6] {
        for nth in [1, 2] {
            for (at, tears) in [(At::Before, &all[..]), (At::After, &all[..1])] {
                for &tear in tears {
                    seed += 1;
                    let outcome = case(write, nth, at, tear, seed);
                    eprintln!("P1: record {write:?} sync {nth} {at:?}, {tear:?}: {outcome}");
                }
            }
        }
    }
}
