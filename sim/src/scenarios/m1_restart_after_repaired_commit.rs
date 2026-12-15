//! Restart with a committed block whose finalization marshal lost (execution AP6). CW documents
//! that an unclean stop during marshal's concurrent sync of its two finalized archives can keep
//! a block durable without its finalization (pinned `marshal/core/actor.rs:2142-2145`). n = 7,
//! idle, healthy links.
//!
//! Member 4 is killed and its finalizations archive (`marshal-finalizations-by-height-*`) is
//! copied as synced. It restarts, commits at least `GAP` more heights, and is killed again; the
//! copy is put back. Its blocks archive and its store then hold committed blocks above every
//! finalization it keeps, as a torn sync of the finalizations archive leaves them.
//!
//! **Limit** (Codex 6f, Medium 1): the copy loses finalizations that were durable, and marshal
//! keeps a processed height and round cutoff set while it held them. A real torn sync loses at
//! most one sync's batch, and CW dispatches only after both archives sync (`actor.rs:2024-2044`).
//! So this state is a superset of a torn sync's, not one CW is shown to reach.
//!
//! Bars: it starts again (AP6 picks marshal's and Simplex's floors from the older finalization,
//! with no corruption stop), its committed tip is not below the one before the kill, and within
//! `RESUME` it finalizes a block built after its restart; one chain at the end.

use std::time::Duration;

use commonware_runtime::{Blob as _, Clock as _, Runner as _, Storage as _, WriteOptions};

use crate::coded::ns;
use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 7;
const TORN: usize = 4;
/// Heights the member commits between the copy and the second kill.
const GAP: u64 = 10;
const RESUME: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_millis(100);

type Blobs = Vec<(Vec<u8>, Vec<u8>)>;

fn partitions() -> Vec<String> {
    ["metadata", "key", "value"]
        .iter()
        .map(|kind| format!("{}marshal-finalizations-by-height-{kind}", ns::prefix(TORN)))
        .collect()
}

/// A stopped member's partition as synced, blob by blob.
async fn copy(sim: &Coded, partition: &str) -> Blobs {
    let names = sim.context.scan(partition).await.unwrap_or_default();
    names
        .into_iter()
        .map(|name| {
            let bytes = sim
                .context
                .logical_blob(partition, &name)
                .unwrap_or_default();
            (name, bytes)
        })
        .collect()
}

/// Replaces a stopped member's `partition` with `blobs`, each written and synced.
async fn install(sim: &Coded, partition: &str, blobs: &Blobs) {
    let _ = sim.context.remove(partition, None).await;
    for (name, bytes) in blobs {
        let (blob, _) = sim.context.open(partition, name).await.expect("open blob");
        blob.write_at(0, bytes.clone(), WriteOptions::default())
            .await
            .expect("write blob");
        blob.sync().await.expect("sync blob");
    }
}

fn tip(sim: &Coded, i: usize) -> u64 {
    sim.tip(i).map_or(0, |t| t.height)
}

fn restart_after_repaired_commit(seed: u64) {
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::IDLE,
        )
        .await;
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(5)).await;

        // The finalizations archive as synced at the first kill.
        let copied_at = tip(&sim, TORN);
        sim.kill(TORN).await;
        let mut copies = Vec::new();
        for partition in partitions() {
            let blobs = copy(&sim, &partition).await;
            assert!(!blobs.is_empty(), "{partition} is empty");
            copies.push((partition, blobs));
        }

        // More commits, then the archive loses every finalization since the copy.
        sim.start(TORN).await;
        while tip(&sim, TORN) < copied_at + GAP {
            sim.context.sleep(STEP).await;
        }
        let before = tip(&sim, TORN);
        sim.kill(TORN).await;
        for (partition, blobs) in &copies {
            install(&sim, partition, blobs).await;
        }

        sim.context.sleep(Duration::from_secs(1)).await;
        let restarted = ms(sim.context.current());
        sim.start(TORN).await;
        let after = tip(&sim, TORN);
        assert!(
            after >= before,
            "member {TORN} restarted at height {after}, below its {before} before the kill"
        );
        let resumed = loop {
            let built = sim.meter.built_between(restarted, u64::MAX);
            if built
                .iter()
                .any(|(block, _)| sim.meter.finalized_at(TORN, block).is_some())
            {
                break ms(sim.context.current()) - restarted;
            }
            assert!(
                ms(sim.context.current()) - restarted <= RESUME.as_millis() as u64,
                "member {TORN} finalized no block built within {RESUME:?} of its restart"
            );
            sim.context.sleep(STEP).await;
        };

        sim.context.sleep(Duration::from_secs(2)).await;
        sim.check().await;
        let tips = sim.agreed_tips().await;
        println!(
            "m1_restart_after_repaired_commit: member {TORN}'s finalizations copied at height \
             {copied_at}, put back after it committed to {before}; restarted at {after}, \
             finalized a new block {resumed} ms after its restart; tips {tips:?}"
        );
    });
}

/// A member restarts with committed blocks above every finalization its marshal kept, and
/// finalizes again.
#[test]
fn m1_restart_after_repaired_commit() {
    restart_after_repaired_commit(0x6a);
}
