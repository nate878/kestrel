//! B3 on the coded stack (consensus spec B3; Codex review of PR 5c): a coded signer killed at
//! the instant it releases a finalize vote, inside the send and before any other task runs,
//! comes back with the block in its storage. The probe (`coded/durable.rs`) finds the block in
//! the node's synced bytes at release; reopening marshal's caches from that storage, as a
//! restart does, finds it too; restarted, the member finalizes on the same chain.

use std::time::Duration;

use commonware_consensus::types::View;
use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::run::Coded;
use crate::coded::{durable, ns};
use crate::committee::Validators;
use crate::harness::runner;
use crate::ledger::D;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const VICTIM: usize = 2;

#[test]
fn b3_coded_kill_at_finalize_release_keeps_the_block() {
    runner(0x5cb3, Duration::from_secs(120)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(4),
            Home::healthy(3),
            Load::LOADED,
        )
        .await;
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(5)).await;
        sim.trip(VICTIM, View::zero());
        let mut waited = 0;
        while sim.tripped().is_none() && waited < 5_000 {
            sim.context.sleep(Duration::from_millis(1)).await;
            waited += 1;
        }
        let (view, block, durable) = sim.tripped().expect("the victim released a finalize");
        sim.kill(VICTIM).await;
        assert!(
            durable,
            "view {view}: block not durable at the finalize's release"
        );
        assert!(
            durable::reopen(
                &sim.context,
                &ns::prefix(VICTIM),
                &block,
                &sim.validators.keys[0]
            )
            .await,
            "view {view}: the reopened caches lost the block"
        );
        // The probe can say no: a block this member never stored.
        assert!(!durable::holds(
            &sim.context,
            &ns::prefix(VICTIM),
            view,
            &D::from([7; 32])
        ));

        sim.start(VICTIM).await;
        let restarted = ms(sim.context.current());
        sim.context.sleep(Duration::from_secs(10)).await;
        let end = ms(sim.context.current());
        sim.context.sleep(Duration::from_secs(3)).await;
        // Certification and finalized ancestry agree across members (M3, B1–B3), and the
        // restarted member has stored every finalized block, the tripped one included.
        sim.check().await;
        sim.check_repair(end).await;
        let after = sim.meter.built_between(restarted, end);
        assert!(
            after
                .iter()
                .any(|(b, _)| sim.meter.finalized_at(VICTIM, b).is_some()),
            "the restarted member finalized nothing new"
        );
        assert!(sim.meter.delivered_at(VICTIM, &block).is_some());
    });
}
