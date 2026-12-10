//! T12 (signer spec AR3, D4): a member restored from an old copy of its voter journal, and
//! restarted without the wizard, can double-vote. The run is non-vacuous: it fails unless X
//! releases a notarize conflicting under D4 with its earlier one, and the peers still in that
//! view report the pair as evidence naming X. With X and the Byzantine leader counted as
//! Byzantine (2 = f at n = 7), safety holds.
//!
//! Script, n = 7: the Byzantine leader L of view v runs no engine. Once X has entered v (its
//! journal holds v − 1's notarization), X's durable journal is copied. L sends proposal A to X
//! alone, and X notarizes A. X is killed, its journal is restored from the copy, and X is
//! started again. L sends a different proposal B for v to X alone, and X notarizes B. All of
//! this happens before anyone's leader timeout for v, so the peers still hold X's first vote.

use std::time::Duration;

use bytes::Bytes;
use commonware_codec::Encode as _;
use commonware_consensus::simplex::elector::{Config as ElectorConfig, Elector as _};
use commonware_consensus::simplex::types::{Activity, Proposal, Vote};
use commonware_consensus::types::{Round, View};
use commonware_cryptography::{Hasher as _, Sha256};
use commonware_p2p::{Recipients, Sender as _};
use commonware_runtime::{Clock as _, Runner as _};
use commonware_utils::ordered::Set;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::committee::Validators;
use crate::forge;
use crate::harness::{EPOCH, Sim, runner};
use crate::ledger::D;
use crate::network::{self, Home};
use crate::node::pinned_elector;

const X: usize = 2;

/// The mock application's payload: (round, parent digest, nonce), and its digest.
fn block(round: Round, parent: D, nonce: u64) -> (D, Bytes) {
    let contents = (round, parent, nonce).encode();
    (Sha256::hash(&[&contents]), contents)
}

#[test]
fn t12_restored_journal_double_votes() {
    runner(12, Duration::from_secs(300)).start(|context| async move {
        let validators = Validators::equal(7);
        let participants: Set<ValidatorKey> = validators.keys.clone().try_into().expect("keys");
        let elector = <_ as ElectorConfig<Scheme>>::build(pinned_elector(), &participants);
        let leader =
            |view: u64| elector.elect(Round::new(EPOCH, View::new(view)), ()).get() as usize;
        let l = leader(10);
        assert_ne!(l, X);

        let mut sim = Sim::new(context, validators, Home::healthy(12)).await;
        // L sends nothing until v, so CW's skip heuristic would nullify L's views at once
        // (`batcher/actor.rs:214-235`). Skipping is a local liveness setting, unrelated to the
        // rollback: disable it so X waits its leader timeout in v.
        sim.timeouts.skip = None;
        let mut l_vote = network::register(&sim.oracle, &sim.validators.keys[l])
            .await
            .vote
            .0;
        let honest: Vec<usize> = (0..7).filter(|&i| i != l).collect();
        for &i in &honest {
            sim.start(i).await;
        }
        sim.finalized(&honest, View::new(8)).await;

        // The next view L leads, far enough ahead that X has not reached it.
        let current = sim.last_finalized(X).get() + 2;
        let v = (current..)
            .find(|&view| leader(view) == l)
            .expect("L leads a view");
        assert_ne!(leader(v - 1), l, "v - 1 is notarized by an honest leader");

        // Wait until X has entered v and journaled v - 1's notarization.
        let parent = loop {
            if let Some(n) = sim.reporter(X).notarizations.lock().get(&View::new(v - 1)) {
                break n.proposal.payload;
            }
            sim.context.sleep(Duration::from_millis(5)).await;
        };
        sim.context.sleep(Duration::from_millis(200)).await;
        assert!(
            !sim.ledger.views_voted(X).contains(&View::new(v)),
            "X voted in v before L proposed"
        );
        let snapshot = sim.snapshot_journal(X).await;
        assert!(!snapshot.is_empty(), "the copied journal is not empty");

        let x_key = sim.validators.keys[X].clone();
        let round = Round::new(EPOCH, View::new(v));
        let mut propose = async |sim: &Sim, nonce: u64| {
            let (digest, contents) = block(round, parent, nonce);
            sim.ledger.record_block(digest, &contents);
            sim.relay.broadcast(
                &sim.validators.keys[l],
                Recipients::One(x_key.clone()),
                (digest, contents),
            );
            let proposal = Proposal::new(round, View::new(v - 1), digest);
            let vote = Vote::<Scheme, D>::Notarize(forge::notarize(&sim.validators, l, &proposal));
            let before = sim.ledger.released_at(X, View::new(v));
            l_vote.send(Recipients::One(x_key.clone()), vote.encode().to_vec(), true);
            while sim.ledger.released_at(X, View::new(v)) == before {
                sim.context.sleep(Duration::from_millis(1)).await;
            }
        };

        // X notarizes A, is rolled back to the copy and restarted, then notarizes B.
        propose(&sim, 1).await;
        sim.kill(X).await;
        sim.restore_journal(X, &snapshot).await;
        sim.start(X).await;
        // The restarted X registers with the relay and replays inside its own task: propose
        // only once replay has restored v - 1's notarization, so X is back in v.
        while !sim
            .reporter(X)
            .notarizations
            .lock()
            .contains_key(&View::new(v - 1))
        {
            sim.context.sleep(Duration::from_millis(1)).await;
        }
        propose(&sim, 2).await;
        let conflicting = sim.ledger.conflicts().into_iter().any(|c| {
            c.signer == X as u32 && c.view == View::new(v) && c.rule == "notarize, notarize"
        });
        assert!(
            conflicting,
            "X did not release a conflicting notarize: {:?}",
            sim.ledger.conflicts()
        );

        let peers: Vec<usize> = honest.iter().copied().filter(|&i| i != X).collect();
        sim.finalized(&peers, View::new(v + 10)).await;
        let evidence = peers.iter().filter(|&&i| {
            sim.reporter(i)
                .faults
                .lock()
                .get(&x_key)
                .is_some_and(|views| {
                    views.get(&View::new(v)).is_some_and(|activities| {
                        activities
                            .iter()
                            .any(|a| matches!(a, Activity::ConflictingNotarize(_)))
                    })
                })
        });
        assert!(
            evidence.count() > 0,
            "no peer reported X's conflicting notarizes"
        );
        sim.check(&[l, X]);
    });
}
