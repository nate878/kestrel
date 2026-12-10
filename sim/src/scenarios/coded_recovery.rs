//! The coded parts of T5 and T6 (consensus spec "Test plan"; PR 5c): a late member syncs
//! every finalized block through CW's marshal (B4), and a notarized block no honest member can
//! rebuild ends with its view nullified (B2).

use std::time::Duration;

use commonware_consensus::simplex::types::Certificate;
use commonware_consensus::types::View;
use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::app::Load;
use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::meter::ms;
use crate::network::Home;

const STEP: Duration = Duration::from_millis(100);

/// Polls `done` every 100 ms of simulated time; fails with `what` after `limit`.
async fn wait(sim: &Coded, limit: Duration, what: &str, done: impl Fn(&Coded) -> bool) {
    let mut waited = Duration::ZERO;
    while !done(sim) {
        assert!(waited < limit, "{what}: not within {limit:?}");
        sim.context.sleep(STEP).await;
        waited += STEP;
    }
}

/// T5 with coded blocks: a member starts `late` after the rest. It must receive every block
/// the others finalized before it joined, in height order and stored, through marshal's
/// backfill (B4), then finalize blocks built after it joined and vote again.
fn late_join(seed: u64, late: Duration) {
    runner(seed, late + Duration::from_secs(300)).start(|context| async move {
        let mut sim = Coded::new(context, Validators::equal(7), Home::healthy(seed), Load::LOADED)
            .await;
        let member = 3;
        for i in (0..7).filter(|&i| i != member) {
            sim.start(i).await;
        }
        sim.context.sleep(late).await;
        let joined = ms(sim.context.current());
        let before: Vec<_> = sim
            .meter
            .built_between(0, joined)
            .into_iter()
            .filter(|(block, _)| sim.meter.finalized_at(0, block).is_some())
            .map(|(block, _)| block)
            .collect();
        assert!(before.len() > 10, "too little history to sync: {}", before.len());
        sim.start(member).await;

        wait(&sim, Duration::from_secs(120), "block sync", |sim| {
            before
                .iter()
                .all(|block| sim.meter.delivered_at(member, block).is_some())
        })
        .await;
        let synced = ms(sim.context.current()) - joined;
        wait(&sim, Duration::from_secs(60), "finality after joining", |sim| {
            sim.meter
                .built_between(joined, u64::MAX)
                .iter()
                .any(|(block, _)| sim.meter.finalized_at(member, block).is_some())
        })
        .await;
        let first = sim
            .meter
            .built_between(joined, u64::MAX)
            .iter()
            .filter_map(|(block, _)| sim.meter.finalized_at(member, block))
            .min()
            .expect("finalized after joining")
            - joined;
        assert!(
            sim.ledger
                .views_voted(member)
                .iter()
                .any(|v| v.get() > 1),
            "the late member never voted"
        );
        println!(
            "T5 coded: {} blocks synced in {synced} ms; first finalization of a new block {first} ms after joining",
            before.len()
        );
        sim.check();
    });
}

#[test]
fn t5_coded_block_sync() {
    late_join(0x5c05, Duration::from_secs(30));
}

/// Nightly: five minutes late.
#[test]
#[ignore = "long simulation: nightly"]
fn t5_coded_block_sync_long() {
    late_join(0x5c05, Duration::from_secs(300));
}

/// T6's B2 run. From a point in a healthy run, no member relays its shard (as if each honest
/// shard holder died right after validating its shard and voting, before relaying), and no
/// member serves whole blocks; once the first block built after that point is notarized, its
/// leader is killed. Every other member must nullify that view; the block is never finalized;
/// after the relays and the leader come back, the chain moves on.
#[test]
fn t6_b2_unrebuildable_notarization_is_nullified() {
    runner(0x5c06, Duration::from_secs(300)).start(|context| async move {
        let mut sim =
            Coded::new(context, Validators::equal(7), Home::healthy(6), Load::LOADED).await;
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(10)).await;
        for gate in &sim.gates {
            gate.drop_relays(true);
            gate.drop_backfill(true);
        }
        let armed = ms(sim.context.current());
        wait(&sim, Duration::from_secs(10), "a block built", |sim| {
            !sim.meter.built_between(armed, u64::MAX).is_empty()
        })
        .await;
        let (block, built) = sim.meter.built_between(armed, u64::MAX)[0];
        let view = View::new(built.view);
        let leader = built.by;
        let notarized = |sim: &Coded, i: usize| {
            sim.ledger.certificates_of(i).iter().any(|(c, _)| {
                matches!(c, Certificate::Notarization(n) if n.proposal.round.view() == view)
            })
        };
        wait(&sim, Duration::from_secs(5), "the notarization", |sim| {
            (0..7).any(|i| notarized(sim, i))
        })
        .await;
        sim.kill(leader).await;
        let others: Vec<usize> = (0..7).filter(|&i| i != leader).collect();
        wait(&sim, Duration::from_secs(30), "the nullification", |sim| {
            others.iter().all(|&i| {
                sim.ledger.certificates_of(i).iter().any(|(c, _)| {
                    matches!(c, Certificate::Nullification(n) if n.round.view() == view)
                })
            })
        })
        .await;
        // Certification never succeeded: the notarization stayed uncertified (B2, not B3).
        for &i in &others {
            assert!(
                !sim.ledger.certificates_of(i).iter().any(|(c, certified)| {
                    *certified && matches!(c, Certificate::Notarization(n) if n.proposal.round.view() == view)
                }),
                "member {i} certified view {view}"
            );
        }
        println!("T6 B2: view {view} (leader {leader}) notarized, not rebuildable, nullified");
        for gate in &sim.gates {
            gate.drop_relays(false);
            gate.drop_backfill(false);
        }
        sim.start(leader).await;
        let resumed = ms(sim.context.current());
        wait(&sim, Duration::from_secs(30), "progress after", |sim| {
            sim.meter
                .built_between(resumed, u64::MAX)
                .iter()
                .any(|(b, _)| others.iter().all(|&i| sim.meter.finalized_at(i, b).is_some()))
        })
        .await;
        sim.context.sleep(Duration::from_secs(5)).await;
        let finalized = sim.ledger.finalized();
        assert!(
            finalized
                .iter()
                .all(|(_, v, payload)| *v != view && payload.block() != block),
            "the unrebuildable block or its view was finalized"
        );
        sim.check();
    });
}
