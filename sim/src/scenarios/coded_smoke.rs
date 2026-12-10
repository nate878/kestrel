//! The coded stack runs: CW's coding marshal under Simplex finalizes dummy-payload blocks at
//! the loaded pace, and every scenario check passes (PR 5c).

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::app::Load;
use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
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
        sim.check();
    });
}
