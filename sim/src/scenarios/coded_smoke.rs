//! The coded stack runs: the real node (M1 PR 6e) finalizes loaded blocks of real transfers,
//! and every scenario check passes. Each real finalization's bytes name the block its coded
//! commitment names, as the store reads them (execution spec, WAL entry). A healthy run drops
//! no own vote at the vote sender's rate limit (decision 0047's burst of 3).

use std::time::Duration;

use commonware_codec::Encode as _;
use commonware_runtime::{Clock as _, Runner as _};
use kestrel_consensus::finalization::finalized_block;

use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

#[test]
fn coded_stack_finalizes_loaded_blocks() {
    runner(0x5c01, Duration::from_secs(120)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(4),
            Home::healthy(1),
            Load::LOADED,
        )
        .await;
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(5)).await;
        sim.meter.open(sim.context.current());
        let from = ms(sim.context.current());
        sim.context.sleep(Duration::from_secs(10)).await;
        let to = ms(sim.context.current());
        sim.meter.close(sim.context.current());
        sim.context.sleep(Duration::from_secs(3)).await;
        let report = sim.report(from, to);
        println!("{report}");
        assert!(report.final_blocks > 0, "no block finalized");
        assert!(report.payments > 0, "no transfer finalized");
        let refused = sim.votes.refused();
        assert!(
            refused.is_empty(),
            "own votes refused at the rate limit, (member, peer): {refused:?}"
        );
        let finalizations = sim.reporters[0][0].finalizations.lock().clone();
        assert!(!finalizations.is_empty());
        for (view, (finalization, _)) in finalizations {
            let named = finalized_block(&finalization.encode());
            assert_eq!(
                named,
                Some(finalization.proposal.payload.block()),
                "view {view}"
            );
        }
        sim.check().await;
    });
}
