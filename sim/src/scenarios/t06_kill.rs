//! T6 (B3, L3, signer spec J1): kill -9 mid-block. A random member is killed at random points
//! every 10–60 s and restarted from its storage after up to 15 s; storing a block takes 30 ms,
//! so some kills land mid-write. No safety violation; each restart votes again while the others
//! keep finalizing; every finalized block is on disk at members over W/3.
//!
//! B2 (killing a notarized block's honest shard holders before relaying) needs coded blocks,
//! which the mock application lacks: it comes with PR 5c's real block spreading.
//!
//! L3 recovery checks: a member is killed and restarted once the rest are far ahead, with every
//! certificate-channel message to it dropped. By nullification it is first held in `HOLD`
//! while every node refuses certification from there (`l3::hold`), and killed once it has
//! voted in `HOLD`.

use std::time::Duration;

use commonware_consensus::types::{View, ViewDelta};
use commonware_runtime::{Clock as _, Runner as _};
use rand::{RngExt as _, SeedableRng as _, rngs::StdRng};

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::l3::{self, Kind, Lagging};
use crate::network::Home;

fn kills(seed: u64, minutes: u64) {
    runner(seed, Duration::from_secs(minutes * 60 + 600)).start(|context| async move {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut sim = Sim::new(context, Validators::equal(7), Home::healthy(seed)).await;
        sim.certify_delay = Duration::from_millis(30);
        sim.start_all().await;
        sim.finalized(&(0..7).collect::<Vec<_>>(), View::new(5))
            .await;

        let (mut cycles, mut mid_write) = (0, 0);
        let end = Duration::from_secs(minutes * 60);
        let mut elapsed = Duration::ZERO;
        while elapsed < end {
            let wait = Duration::from_millis(rng.random_range(10_000..=60_000));
            sim.context.sleep(wait).await;
            let victim = rng.random_range(0..7);
            let others: Vec<usize> = (0..7).filter(|&i| i != victim).collect();
            let voted = sim.voted_view(victim);
            let finalized = others.iter().map(|&i| sim.last_finalized(i)).max();
            if !sim.ledger.unfinished_certifications(victim).is_empty() {
                mid_write += 1;
            }
            sim.kill(victim).await;
            let down = Duration::from_millis(rng.random_range(0..=15_000));
            sim.context.sleep(down).await;
            sim.start(victim).await;
            sim.wait(
                Duration::from_secs(60),
                "the restarted member votes again",
                |sim| sim.voted_view(victim) > voted,
            )
            .await;
            let now = others.iter().map(|&i| sim.last_finalized(i)).max();
            assert!(
                now > finalized,
                "the others stopped finalizing while {victim} was down"
            );
            cycles += 1;
            elapsed += wait + down;
        }
        assert!(
            mid_write > 0,
            "no kill landed during a block write in {cycles} kills"
        );
        sim.check(&[]);

        // Every finalized block is on disk at members weighing over W/3.
        let total = u128::from(sim.validators.committee().total());
        for (_, view, block) in sim.ledger.finalized() {
            let holders = (0..7).filter(|&i| sim.ledger.synced_blocks(i).contains(&block));
            let weight = sim.validators.weight_of(holders);
            assert!(
                3 * weight > total,
                "block of view {view} held by weight {weight}"
            );
        }
        eprintln!("t6: {cycles} kills, {mid_write} during a block write");
    });
}

#[test]
fn t6_kill_restart() {
    kills(61, 3);
}

/// The spec's 30 minutes (nightly).
#[test]
#[ignore = "long simulation: nightly"]
fn t6_kill_restart_thirty_minutes() {
    kills(62, 30);
}

const LAG: usize = 3;
const HOLD: View = View::new(12);

/// One run of the L3 recovery check on `seed`.
fn restarted(seed: u64, l3: bool, kind: Kind) -> Lagging {
    l3::with_l3(l3, || {
        runner(seed, Duration::from_secs(300)).start(|context| async move {
            let mut sim = Sim::new(context, Validators::equal(7), Home::healthy(seed)).await;
            let from = match kind {
                Kind::Nullification => {
                    l3::hold(&sim, LAG, HOLD, kind);
                    HOLD
                }
                _ => {
                    sim.inbound[LAG].drop_certificates(true);
                    View::zero()
                }
            };
            sim.start_all().await;
            match kind {
                Kind::Nullification => {
                    sim.wait(Duration::from_secs(60), "voted in HOLD", |sim| {
                        sim.ledger.released_at(LAG, HOLD) > 0
                    })
                    .await;
                }
                _ => sim.finalized(&[LAG], View::new(10)).await,
            }
            sim.kill(LAG).await;
            let voted = sim.voted_view(LAG);
            let ahead = voted.saturating_add(ViewDelta::new(6));
            sim.wait(Duration::from_secs(60), "peers ahead", |sim| {
                (0..7).all(|i| i == LAG || sim.voted_view(i) >= ahead)
            })
            .await;
            sim.inbound[LAG].pass_votes();
            let _ = l3::drain();
            sim.start(LAG).await;
            l3::settle(&sim, LAG, HOLD).await;
            sim.check(&[]);
            l3::lagging(&sim, LAG, from)
        })
    })
}

#[test]
fn t6_l3_recovery_by_finalization() {
    let on = restarted(63, true, Kind::Finalization);
    let off = restarted(63, false, Kind::Finalization);
    l3::assert_recovery(&on, &off, Kind::Finalization);
}

#[test]
fn t6_l3_recovery_by_nullification() {
    let on = restarted(64, true, Kind::Nullification);
    let off = restarted(64, false, Kind::Nullification);
    l3::assert_recovery(&on, &off, Kind::Nullification);
}
