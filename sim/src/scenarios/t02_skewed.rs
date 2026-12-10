//! T2 (W3, W5, V5): skewed stakes under the cap. With the f heaviest members offline, and in a
//! second run the f lightest, the chain keeps finalizing, and every finalization any node holds
//! carries signer weight of at least Q.

use std::time::Duration;

use commonware_consensus::types::View;
use commonware_runtime::Runner as _;

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::network::Home;

/// n = 7: W = 25, top-2 = 8, 3 × 8 = 24 < 25.
const N7: [u64; 7] = [4, 4, 4, 4, 3, 3, 3];
/// n = 13: W = 159, top-4 = 51, 3 × 51 = 153 < 159.
const N13: [u64; 13] = [13, 13, 13, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12];

#[derive(Clone, Copy)]
enum Offline {
    Heaviest,
    Lightest,
}

fn run(weights: &'static [u64], offline: Offline, seed: u64) {
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let validators = Validators::new(weights, 0);
        let (n, f) = (validators.n(), validators.f());
        let order = validators.by_weight_desc();
        let off = match offline {
            Offline::Heaviest => order[..f].to_vec(),
            Offline::Lightest => order[n - f..].to_vec(),
        };
        let on: Vec<usize> = (0..n).filter(|i| !off.contains(i)).collect();
        let quorum = validators.committee().quorum();

        let mut sim = Sim::new(context, validators, Home::healthy(seed)).await;
        for &i in &on {
            sim.start(i).await;
        }
        sim.finalized(&on, View::new(20)).await;
        sim.check(&off);

        for &i in &on {
            let finalizations = sim.reporter(i).finalizations.lock();
            assert!(!finalizations.is_empty());
            for (view, (finalization, _)) in finalizations.iter() {
                let signers = finalization
                    .certificate
                    .signers
                    .iter()
                    .map(|p| p.get() as usize);
                let weight = sim.validators.weight_of(signers);
                assert!(
                    weight >= quorum,
                    "member {i}: finalization of view {view} weighs {weight} < Q = {quorum}"
                );
            }
        }
    });
}

#[test]
fn t2_n7_heaviest_f_offline() {
    run(&N7, Offline::Heaviest, 21);
}

#[test]
fn t2_n7_lightest_f_offline() {
    run(&N7, Offline::Lightest, 22);
}

#[test]
fn t2_n13_heaviest_f_offline() {
    run(&N13, Offline::Heaviest, 23);
}

#[test]
fn t2_n13_lightest_f_offline() {
    run(&N13, Offline::Lightest, 24);
}
