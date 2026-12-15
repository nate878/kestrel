//! M1 state sync (decision 0053, D-5; storage Y1–Y5). n = 4, idle, healthy links.
//!
//! Member 3 is killed and loses its store and marshal's data, keeping its signer record and
//! vote journal. It restarts with `Begin::Sync`: it takes a peer's offer as X, verified through
//! its finalization, syncs the state, backfills and finishes the handover over the sync
//! channel's resolver, then opens through G4 and runs.
//!
//! - `m1_state_sync_young_chain`: a young chain (Y4: b = 0). Bars: the member starts at an X
//!   above genesis, then votes, stores and finalizes a block built after its restart; one chain
//!   at the end.
//! - `m1_state_sync_restarts`: the syncing start is killed before it finishes (before marshal
//!   holds X) and resumes; once synced, a plain restart opens the synced stores as they are
//!   (after marshal installs X; AP6). Bars as above, after each restart.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 4;
const LOST: usize = 3;
/// How long the restarted member has to finalize a block built after its restart.
const RESUME: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(100);

fn tip(sim: &Coded, i: usize) -> u64 {
    sim.tip(i).map_or(0, |t| t.height)
}

/// A run with every member started and the chain past genesis.
async fn running(context: commonware_runtime::deterministic::Context, seed: u64) -> Coded {
    let mut sim = Coded::new(
        context,
        Validators::equal(N),
        Home::healthy(seed),
        Load::IDLE,
    )
    .await;
    sim.start_all().await;
    while tip(&sim, 0) < 20 {
        sim.context.sleep(STEP).await;
    }
    sim
}

/// Waits until `LOST` finalizes a block built after `since` (ms); how long that took.
async fn finalizes_after(sim: &Coded, since: u64) -> u64 {
    loop {
        let built = sim.meter.built_between(since, u64::MAX);
        if built
            .iter()
            .any(|(block, _)| sim.meter.finalized_at(LOST, block).is_some())
        {
            return ms(sim.context.current()) - since;
        }
        assert!(
            ms(sim.context.current()) - since <= RESUME.as_millis() as u64,
            "member {LOST} finalized no block built within {RESUME:?} of its restart"
        );
        sim.context.sleep(STEP).await;
    }
}

/// Kills `LOST` and removes its stores and marshal's data.
async fn lose(sim: &mut Coded) {
    sim.kill(LOST).await;
    sim.lose_stores(LOST);
    // The others move on without it: three of four hold more than two thirds of the stake.
    sim.context.sleep(Duration::from_secs(2)).await;
}

fn young_chain(seed: u64) {
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let mut sim = running(context, seed).await;
        lose(&mut sim).await;
        let restarted = ms(sim.context.current());
        sim.start(LOST).await;
        let x = tip(&sim, LOST);
        assert!(x > 0, "member {LOST} synced to genesis");
        let resumed = finalizes_after(&sim, restarted).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        sim.check().await;
        let tips = sim.agreed_tips().await;
        println!(
            "m1_state_sync_young_chain: member {LOST} synced to X = {x} and finalized a new \
             block {resumed} ms after its restart; tips {tips:?}"
        );
    });
}

fn restarts(seed: u64) {
    runner(seed, Duration::from_secs(400)).start(|context| async move {
        let mut sim = running(context, seed).await;
        lose(&mut sim).await;
        // Killed while it syncs: nothing it fetched is installed yet.
        let started = sim.start_within(LOST, Duration::from_millis(100)).await;
        assert!(!started, "the syncing start finished within 100 ms");
        sim.context.sleep(Duration::from_secs(1)).await;
        let restarted = ms(sim.context.current());
        sim.start(LOST).await;
        let x = tip(&sim, LOST);
        assert!(x > 0, "member {LOST} synced to genesis");
        let first = finalizes_after(&sim, restarted).await;

        // Synced, it restarts as any member does.
        let before = tip(&sim, LOST);
        sim.kill(LOST).await;
        sim.context.sleep(Duration::from_secs(1)).await;
        let again = ms(sim.context.current());
        sim.start(LOST).await;
        assert!(tip(&sim, LOST) >= before, "the synced stores lost heights");
        let second = finalizes_after(&sim, again).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        sim.check().await;
        println!(
            "m1_state_sync_restarts: resumed to X = {x}, finalizing after {first} ms; restarted \
             from its synced stores at {before}, finalizing after {second} ms"
        );
    });
}

/// A member that lost its stores syncs them from its peers on a young chain and finalizes
/// again.
#[test]
fn m1_state_sync_young_chain() {
    young_chain(0x8c1);
}

/// A syncing start killed part-way resumes, and a synced member restarts from its stores.
#[test]
fn m1_state_sync_restarts() {
    restarts(0x8c2);
}
