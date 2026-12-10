//! T4 (L1–L4): selective delivery. In n = 4, Byzantine member `B` sends its votes for every
//! view it leads (its proposal among them) to two honest members only, so only they assemble
//! that view's certificates, and they keep finalizing with `B` without the third honest member
//! `D`. Repeated over 100 views after a short warm-up: in every such view both intended recipients report the
//! notarization and the finalization, `D` never notarizes it, and `D` leaves it and votes again.
//!
//! L3 recovery check by finalization: from a view `B` leads on, `B` sends `D` nothing and every
//! certificate-channel message to `D` is dropped. `D` stalls in that view, the rest keep
//! finalizing past it + 3, and only L3 can bring `D` back.

use std::time::Duration;

use commonware_consensus::Viewable as _;
use commonware_consensus::simplex::elector::Elector as _;
use commonware_consensus::simplex::types::Certificate;
use commonware_consensus::types::{Round, View};
use commonware_runtime::Runner as _;
use commonware_utils::ordered::Set;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::committee::Validators;
use crate::harness::{EPOCH, Sim, runner};
use crate::l3::{self, Kind, Lagging};
use crate::ledger::D;
use crate::network::Home;
use crate::node::{Elector, pinned_elector};

const B: usize = 3;
const D: usize = 0;

/// Whether `B` leads `view` under the pinned leader configuration.
fn led_by_b(validators: &Validators) -> impl Fn(View) -> bool + Send + 'static {
    let participants: Set<ValidatorKey> = validators.keys.clone().try_into().expect("keys");
    let elector = <Elector as commonware_consensus::simplex::elector::Config<Scheme>>::build(
        pinned_elector(),
        &participants,
    );
    move |view| elector.elect(Round::new(EPOCH, view), ()).get() as usize == B
}

/// The 100 views checked: those after a short warm-up, in which views can be nullified while
/// the members start one after another.
const SEGMENT: std::ops::Range<u64> = 5..105;

#[test]
fn t4_selective_delivery() {
    runner(41, Duration::from_secs(300)).start(|context| async move {
        let mut sim = Sim::new(context, Validators::equal(4), Home::healthy(41)).await;
        let led = led_by_b(&sim.validators);
        sim.inbound[D].drop_votes(move |from, vote| from == B && led(vote.view()));
        sim.start_all().await;
        sim.finalized(&[0, 1, 2], View::new(SEGMENT.end + 5)).await;

        let led = led_by_b(&sim.validators);
        let selective: Vec<View> = SEGMENT.map(View::new).filter(|&v| led(v)).collect();
        assert!(selective.len() >= 20, "{} selective views", selective.len());
        let voted = sim.ledger.views_voted(D);
        for &view in &selective {
            // The intended recipients assembled the withheld view's certificates and kept
            // finalizing: the view was not nullified.
            for peer in [1, 2] {
                let reported = sim.ledger.certificates_of(peer);
                let at = |kind: fn(&Certificate<Scheme, D>) -> bool| {
                    reported.iter().any(|(c, _)| c.view() == view && kind(c))
                };
                assert!(
                    at(|c| matches!(c, Certificate::Notarization(_))),
                    "{peer} reported no notarization of {view}"
                );
                assert!(
                    at(|c| matches!(c, Certificate::Finalization(_))),
                    "{peer} reported no finalization of {view}"
                );
            }
            // Non-vacuous: D never had the proposal, so it never notarized the view.
            let signer = u32::try_from(D).expect("index");
            assert!(
                !sim.ledger.notarized(signer, EPOCH, view),
                "D notarized {view}"
            );
            let next = view.get() + 4;
            assert!(
                voted
                    .iter()
                    .any(|v| v.get() > view.get() && v.get() <= next),
                "D did not vote again after view {view}"
            );
        }
        sim.check(&[B]);
    });
}

/// One run of the L3 recovery check on `seed`.
fn withheld(seed: u64, l3: bool) -> Lagging {
    l3::with_l3(l3, || {
        runner(seed, Duration::from_secs(300)).start(|context| async move {
            let mut sim = Sim::new(context, Validators::equal(4), Home::healthy(seed)).await;
            let mut log = l3::Log::default();
            let led = led_by_b(&sim.validators);
            let hold = (12..)
                .map(View::new)
                .find(|&v| led(v))
                .expect("B leads a view");
            sim.inbound[D].drop_certificates(true);
            sim.inbound[D].drop_votes(move |from, vote| from == B && vote.view() >= hold);
            sim.start_all().await;
            l3::settle(&sim, &mut log, D, hold).await;
            sim.check(&[B]);
            l3::lagging(&sim, &mut log, D, hold)
        })
    })
}

#[test]
fn t4_l3_recovery_by_finalization() {
    let on = withheld(42, true);
    let off = withheld(42, false);
    l3::assert_recovery(&on, &off, Kind::Finalization);
}
