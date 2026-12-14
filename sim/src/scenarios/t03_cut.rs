//! T3 (L3, L4, W2): one-third cut off. The f heaviest members are partitioned for 60 s and
//! reconnected: the rest keep finalizing. Then f + 1 members are partitioned for 60 s: after an
//! in-flight grace period of `GRACE` (votes and certificates already sent may still land), no
//! node reports, for the rest of the cut, a finalization that no node held then (a cut member
//! may still learn one another member held, through L3), and progress resumes after
//! reconnecting.
//!
//! L3 recovery checks: one member is cut off from view `HOLD` on (every vote to it at that
//! view or above is dropped, and every certificate-channel message to it), so it stalls in
//! exactly that view; the cut lifts once the rest are past `HOLD` + 3, which keeps it
//! sufficiently behind. By finalization the rest keep finalizing; by nullification every node
//! refuses certification from `HOLD` until the member has left it.

use std::collections::BTreeSet;
use std::time::Duration;

use commonware_codec::Encode as _;
use commonware_consensus::Viewable as _;
use commonware_consensus::simplex::types::Certificate;

use commonware_consensus::types::{View, ViewDelta};
use commonware_runtime::{Clock as _, Runner as _};

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::l3::{self, Kind, Lagging};
use crate::network::Home;

/// n = 7 with the f = 2 heaviest just under one-third (8 of 25) and f + 1 over it (12 of 25).
const N7: [u64; 7] = [4, 4, 4, 4, 3, 3, 3];

const CUT: Duration = Duration::from_secs(60);

/// How long votes and certificates already in flight when a cut starts may still land: past
/// the slowest link's delay plus a vote retry.
const GRACE: Duration = Duration::from_secs(2);

#[test]
fn t3_cut_f_then_f_plus_one() {
    runner(31, Duration::from_secs(600)).start(|context| async move {
        let validators = Validators::new(&N7, 0);
        let (n, f) = (validators.n(), validators.f());
        let order = validators.by_weight_desc();
        let all: Vec<usize> = (0..n).collect();
        let mut sim = Sim::new(context, validators, Home::healthy(31)).await;
        sim.start_all().await;
        sim.finalized(&all, View::new(10)).await;

        // f cut off: the rest keep finalizing.
        let cut = &order[..f];
        let rest: Vec<usize> = all.iter().copied().filter(|i| !cut.contains(i)).collect();
        let keys = sim.validators.keys.clone();
        sim.profile.cut(&sim.oracle, &keys, cut).await;
        let before = highest_finalized(&sim, &rest);
        sim.context.sleep(CUT).await;
        let during = highest_finalized(&sim, &rest);
        assert!(
            during > before.saturating_add(ViewDelta::new(10)),
            "f cut: {before} -> {during}"
        );
        sim.profile.heal(&sim.oracle, &keys, cut).await;
        // The cut members are sufficiently behind; only L3 brings them back.
        sim.finalized(&all, during.next()).await;

        // f + 1 cut off: after the grace period, no node reports a finalization that no node
        // held then. A cut member may still learn one another member held, through L3.
        let cut = &order[..=f];
        sim.profile.cut(&sim.oracle, &keys, cut).await;
        sim.context.sleep(GRACE).await;
        let held = finalized(&sim, &all);
        let frozen = highest_finalized(&sim, &all);
        sim.context.sleep(CUT - GRACE).await;
        let formed: Vec<_> = finalized(&sim, &all).difference(&held).cloned().collect();
        assert!(
            formed.is_empty(),
            "f + 1 cut: finalizations no node held after the grace period: {formed:?}"
        );
        sim.profile.heal(&sim.oracle, &keys, cut).await;
        sim.finalized(&all, frozen.saturating_add(ViewDelta::new(5)))
            .await;
        sim.check(&[]);
    });
}

/// Every distinct finalization any of `members` has reported: (view, encoded proposal).
fn finalized(sim: &Sim, members: &[usize]) -> BTreeSet<(View, Vec<u8>)> {
    members
        .iter()
        .flat_map(|&i| sim.ledger.certificates_of(i))
        .filter_map(|(c, _)| match c {
            Certificate::Finalization(f) => Some((f.view(), f.proposal.encode().to_vec())),
            _ => None,
        })
        .collect()
}

/// The highest view any of `members` has finalized.
fn highest_finalized(sim: &Sim, members: &[usize]) -> View {
    members
        .iter()
        .map(|&i| sim.last_finalized(i))
        .max()
        .unwrap_or(View::zero())
}

/// The member held behind, and the view it is held in.
const LAG: usize = 0;
const HOLD: View = View::new(12);

/// One run of the L3 recovery check on `seed`.
fn held(seed: u64, l3: bool, kind: Kind) -> Lagging {
    l3::with_l3(l3, || {
        runner(seed, Duration::from_secs(300)).start(|context| async move {
            let mut sim = Sim::new(context, Validators::equal(7), Home::healthy(seed)).await;
            let mut log = l3::Log::default();
            l3::hold(&sim, LAG, HOLD, kind);
            sim.start_all().await;
            l3::release_behind(&sim, LAG, HOLD).await;
            l3::settle(&sim, &mut log, LAG, HOLD).await;
            sim.check(&[]);
            l3::lagging(&sim, &mut log, LAG, HOLD)
        })
    })
}

#[test]
fn t3_l3_recovery_by_finalization() {
    let on = held(32, true, Kind::Finalization);
    let off = held(32, false, Kind::Finalization);
    l3::assert_recovery(&on, &off, Kind::Finalization);
}

#[test]
fn t3_l3_recovery_by_nullification() {
    let on = held(33, true, Kind::Nullification);
    let off = held(33, false, Kind::Nullification);
    l3::assert_recovery(&on, &off, Kind::Nullification);
}
