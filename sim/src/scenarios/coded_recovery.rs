//! The coded parts of T5 and T6 (consensus spec "Test plan"; PR 5c): a late member syncs
//! every finalized block through CW's marshal (B4); a notarized block no member can rebuild
//! ends with its view nullified, and one whose holders survive within f is rebuilt (B2).

use std::time::Duration;

use commonware_consensus::simplex::types::Certificate;
use commonware_consensus::types::View;
use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::run::Coded;
use crate::coded::votes::Kind;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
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
/// any member finalized before it joined, in height order and stored, through marshal's
/// backfill (B4), and finalize blocks built after it joined and vote again. The two overlap:
/// the member votes and finalizes new blocks while marshal is still backfilling history, so
/// its first new finalization may come before the last historical delivery. B4 asks only that
/// every historical block arrives, in order and stored.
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
        // Every block finalized by any member before the join, in view order (which is height
        // order along the finalized chain).
        let before: Vec<_> = sim
            .meter
            .built_between(0, joined)
            .into_iter()
            .filter(|(block, _)| (0..7).any(|i| sim.meter.finalized_at(i, block).is_some()))
            .map(|(block, built)| (built.view, block))
            .collect::<std::collections::BTreeMap<_, _>>()
            .into_values()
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
        let order: Vec<u64> = before
            .iter()
            .filter_map(|block| sim.meter.delivered_at(member, block))
            .collect();
        assert!(
            order.windows(2).all(|w| w[0] <= w[1]),
            "history delivered out of height order"
        );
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
            "T5 coded: {} blocks finalized before the join synced in {synced} ms; first finalization of a new block {first} ms after joining (the two overlap)",
            before.len()
        );
        sim.check().await;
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

/// T6's B2 runs. Each kills the leader of the first block built after a point in a healthy
/// run, as soon as that block is notarized.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Holders {
    /// The availability proxy: from that point no member relays its shard or serves whole
    /// blocks, which is how honest holders dying before relaying look from the network, while
    /// the holders stay up. No member can rebuild the block: its view must be nullified.
    Unavailable,
    /// The control: relays and backfill stay on, so the block is rebuilt and finalized. With
    /// the proxy's drops removed, the proxy's assertions fail.
    Control,
    /// Holder loss within f: one more shard holder dies with the leader, without having
    /// relayed. f + 1 = 3 shards rebuild a block at n = 7 (CW's `coding_config_for_participants`)
    /// and five holders remain, so the block is rebuilt and finalized.
    LostWithinF,
}

fn b2(seed: u64, holders: Holders) {
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let n = 7;
        let mut sim = Coded::new(
            context,
            Validators::equal(n),
            Home::healthy(6),
            Load::LOADED,
        )
        .await;
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(10)).await;
        if holders == Holders::Unavailable {
            for gate in &sim.gates {
                gate.drop_relays(true);
                gate.drop_backfill(true);
            }
        }
        // The block's leader disperses shards one link away (20 ms or more), so a holder whose
        // relays are dropped within 1 ms of the build has not yet received its shard.
        let armed = ms(sim.context.current());
        let mut waited = 0;
        while sim.meter.built_between(armed, u64::MAX).is_empty() {
            assert!(waited < 10_000, "no block built");
            sim.context.sleep(Duration::from_millis(1)).await;
            waited += 1;
        }
        let (block, built) = sim.meter.built_between(armed, u64::MAX).remove(0);
        let view = View::new(built.view);
        let leader = built.by;
        let mut killed = vec![leader];
        if holders == Holders::LostWithinF {
            let holder = (leader + 1) % n;
            sim.gates[holder].drop_relays(true);
            killed.push(holder);
        }
        let notarized = |sim: &Coded, i: usize| {
            sim.ledger.certificates_of(i).iter().any(|(c, _)| {
                matches!(c, Certificate::Notarization(c) if c.proposal.round.view() == view)
            })
        };
        let certified = |sim: &Coded, i: usize| {
            sim.ledger.certificates_of(i).iter().any(|(c, certified)| {
                *certified
                    && matches!(c, Certificate::Notarization(c) if c.proposal.round.view() == view)
            })
        };
        let nullified = |sim: &Coded, i: usize| {
            sim.ledger
                .certificates_of(i)
                .iter()
                .any(|(c, _)| matches!(c, Certificate::Nullification(c) if c.round.view() == view))
        };
        let finalized = |sim: &Coded, i: usize| sim.meter.finalized_at(i, &block).is_some();
        // Polled every millisecond, so the kill lands before the view can finalize: a 100 ms
        // step let the leader store the finalized block first (6g, seed 0x5c06).
        let mut waited = 0;
        while !(0..n).any(|i| notarized(&sim, i)) {
            assert!(waited < 5_000, "the notarization: not within 5 s");
            sim.context.sleep(Duration::from_millis(1)).await;
            waited += 1;
        }
        for &i in &killed {
            sim.kill(i).await;
        }
        let others: Vec<usize> = (0..n).filter(|i| !killed.contains(i)).collect();
        if holders == Holders::Unavailable {
            wait(&sim, Duration::from_secs(30), "the nullification", |sim| {
                others.iter().all(|&i| nullified(sim, i))
            })
            .await;
            for &i in &others {
                assert!(!certified(&sim, i), "member {i} certified view {view}");
            }
            for gate in &sim.gates {
                gate.drop_relays(false);
                gate.drop_backfill(false);
            }
        } else {
            wait(
                &sim,
                Duration::from_secs(30),
                "the rebuilt block's finalization",
                |sim| others.iter().all(|&i| finalized(sim, i)),
            )
            .await;
        }
        for &i in &killed {
            sim.gates[i].drop_relays(false);
            sim.start(i).await;
        }
        let resumed = ms(sim.context.current());
        wait(
            &sim,
            Duration::from_secs(30),
            "progress at every member",
            |sim| {
                sim.meter
                    .built_between(resumed, u64::MAX)
                    .iter()
                    .any(|(b, _)| (0..n).all(|i| sim.meter.finalized_at(i, b).is_some()))
            },
        )
        .await;
        sim.context.sleep(Duration::from_secs(10)).await;
        let end = ms(sim.context.current());
        sim.context.sleep(Duration::from_secs(3)).await;
        // After the restarts: certification and finalized ancestry. The proxy's view stays
        // nullified: no member but its leader ever votes finalize in it, and its block is never
        // finalized, directly or as an ancestor. The leader holds its own block, synced, so it
        // may certify and vote finalize at the notarization, before its kill lands (B3 checked
        // at that release); one finalize cannot finalize, and D4 (`check`) forbids any member
        // both nullifying and finalizing the view. Certification is reported,
        // not bounded: CW keeps it pending after the nullification (B2), and the restarted
        // leader holds the block in its synced cache and serves it, so it can complete late.
        // Otherwise every member, the restarted ones included, has the rebuilt block finalized
        // and stored. `check` holds every member's finalized chain to one ancestry (M3) and
        // every signer to D4, and `check_repair` every live member to having stored every
        // finalized block.
        let outcome = if holders == Holders::Unavailable {
            for i in (0..n).filter(|&i| i != leader) {
                assert!(
                    sim.votes.sent(i, view.get(), Kind::Finalize).is_none(),
                    "member {i} voted finalize in the nullified view {view}"
                );
            }
            for i in 0..n {
                assert!(!finalized(&sim, i), "member {i} finalized view {view}");
            }
            assert!(
                sim.ledger
                    .finalized()
                    .iter()
                    .all(|(_, v, payload)| *v != view && payload.block() != block),
                "the unrebuildable block or its view was finalized"
            );
            let late: Vec<usize> = (0..n)
                .filter(|&i| i != leader && certified(&sim, i))
                .collect();
            let leader_finalized = sim.votes.sent(leader, view.get(), Kind::Finalize).is_some();
            format!(
                "nullified, never finalized; finalize votes: {} from the leader, none from others; certified late, after the leader returned with the block, at members {late:?}, and by the leader at the notarization",
                if leader_finalized { "one" } else { "none" }
            )
        } else {
            for i in (0..n).filter(|i| !killed.contains(i)) {
                assert!(finalized(&sim, i), "member {i} never finalized view {view}");
                assert!(
                    sim.meter.delivered_at(i, &block).is_some(),
                    "member {i} never stored it"
                );
            }
            // A killed member was down when the view finalized, so its Simplex never reports
            // that finalization. After its restart it finalizes the block all the same, within
            // 30 s: its marshal delivers the block (stored, and committed by its store), and the
            // member reports finalizing a later block, which M3 (`check`) ties to the block's
            // descendants. Finalizing a block finalizes its ancestors.
            for &i in &killed {
                let delivered = sim.meter.delivered_at(i, &block);
                assert!(
                    delivered.is_some_and(|at| at >= resumed && at <= resumed + 30_000),
                    "member {i} did not store view {view}'s block within 30 s of its restart: \
                     {delivered:?}, restarted at {resumed}"
                );
                let later = sim
                    .meter
                    .built_between(resumed, u64::MAX)
                    .iter()
                    .filter_map(|(b, _)| sim.meter.finalized_at(i, b))
                    .min();
                assert!(
                    later.is_some_and(|at| at <= resumed + 30_000),
                    "member {i} finalized nothing after its restart within 30 s: {later:?}"
                );
            }
            "rebuilt, finalized and stored everywhere".to_string()
        };
        sim.check().await;
        sim.check_repair(end).await;
        println!("T6 B2 {holders:?}: view {view} (leader {leader}, killed {killed:?}) {outcome}");
    });
}

#[test]
fn t6_b2_unavailable_notarization_is_nullified() {
    b2(0x5c06, Holders::Unavailable);
}

#[test]
fn t6_b2_control_rebuilds_and_finalizes() {
    b2(0x5c06, Holders::Control);
}

#[test]
fn t6_b2_holders_lost_within_f_rebuild() {
    b2(0x5c06, Holders::LostWithinF);
}
