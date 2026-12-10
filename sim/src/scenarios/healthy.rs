//! A healthy run on the home profile: the baseline every other scenario departs from.

use std::time::{Duration, Instant};

use commonware_consensus::types::View;
use commonware_runtime::Runner as _;

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::network::Home;

#[test]
fn healthy_n7_finalizes() {
    let started = Instant::now();
    runner(1, Duration::from_secs(120)).start(|context| async move {
        let mut sim = Sim::new(context, Validators::equal(7), Home::healthy(1)).await;
        sim.start_all().await;
        sim.finalized(&(0..7).collect::<Vec<_>>(), View::new(50))
            .await;
        sim.check(&[]);
        assert!(sim.ledger.released() > 0);
    });
    eprintln!("wall time {:?}", started.elapsed());
}
