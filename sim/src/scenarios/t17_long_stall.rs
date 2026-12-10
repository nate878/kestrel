//! T17 (L3): a long stall without finalization. n = 7; after minute 1 a test filter drops every
//! finalize vote at every member, so views advance on certified notarizations and
//! nullifications but nothing finalizes. Member `C` is cut off for 10 s every 30 s. Every cut
//! makes it report a fresh stall, which it leaves within 20 s of the cut lifting. Its resolver
//! holds at most one stalled-ask subscriber open at every sample (Patch 5's count, H4: open
//! from the fetch until its delivery is ruled complete or dropped, or it retires), and its
//! stalled views only rise. Over the run, counted replies cause its exits both by notarization
//! and by nullification. After the filter lifts, finalization resumes and the open stalled ask
//! closes.

use std::time::Duration;

use commonware_consensus::simplex::kestrel_test::{self, Event};
use commonware_consensus::simplex::types::Vote;
use commonware_consensus::types::View;
use commonware_runtime::{Clock as _, Runner as _};

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::l3::{self, Kind};
use crate::network::Home;

const C: usize = 6;
/// The most stalled-ask subscribers `C`'s resolver may hold open at a sample.
const ASK_BOUND: usize = 1;

fn open_asks() -> usize {
    kestrel_test::open_stalled_asks(l3::signer(C))
}

fn long_stall(seed: u64, minutes: u64) {
    l3::with_l3(true, || {
        runner(seed, Duration::from_secs(minutes * 60 + 600)).start(|context| async move {
            let mut sim = Sim::new(context, Validators::equal(7), Home::healthy(seed)).await;
            let mut log = l3::Log::default();
            let all: Vec<usize> = (0..7).collect();
            let keys = sim.validators.keys.clone();
            sim.start_all().await;
            sim.context.sleep(Duration::from_secs(60)).await;
            for inbound in &sim.inbound {
                inbound.drop_votes(|_, vote| matches!(vote, Vote::Finalize(_)));
            }
            sim.context.sleep(Duration::from_secs(2)).await;
            let frozen: Vec<View> = all.iter().map(|&i| sim.last_finalized(i)).collect();

            let (mut most, mut credited) = (0, Vec::new());
            let second = Duration::from_secs(1);
            for cycle in 0..(minutes - 1) * 2 {
                log.pull();
                let cut_at = log.events.len();
                sim.profile.cut(&sim.oracle, &keys, &[C]).await;
                for _ in 0..10 {
                    sim.context.sleep(second).await;
                    most = most.max(open_asks());
                }
                sim.profile.heal(&sim.oracle, &keys, &[C]).await;
                for _ in 0..20 {
                    sim.context.sleep(second).await;
                    most = most.max(open_asks());
                }
                log.pull();
                let exit = l3::exit(&log.events[cut_at..], l3::signer(C), View::zero());
                assert!(exit.stall.is_some(), "cycle {cycle}: no fresh stall");
                let stall = exit.stall.expect("a fresh stall");
                assert!(exit.left.is_some(), "cycle {cycle}: never left {stall}");
                // Every view it stalled in during the cycle: which counted reply moved it on.
                let window = &log.events[cut_at..];
                let views: std::collections::BTreeSet<u64> = window
                    .iter()
                    .filter_map(|event| match event {
                        Event::Stalled { signer, view } if *signer == l3::signer(C) => Some(*view),
                        _ => None,
                    })
                    .collect();
                for view in views {
                    credited.extend(l3::exit(window, l3::signer(C), View::new(view)).credited);
                }
            }
            eprintln!("t17: at most {most} open stalled asks; credited exits {credited:?}");
            assert!(most <= ASK_BOUND, "{most} open stalled asks at a sample");
            let now: Vec<View> = all.iter().map(|&i| sim.last_finalized(i)).collect();
            assert_eq!(now, frozen, "finalized while finalize votes were dropped");

            // Stalled views only rise; counted replies caused exits of both kinds.
            let stalls: Vec<u64> = log
                .events
                .iter()
                .filter_map(|event| match event {
                    Event::Stalled { signer, view } if *signer == l3::signer(C) => Some(*view),
                    _ => None,
                })
                .collect();
            assert!(stalls.windows(2).all(|w| w[0] <= w[1]), "stalls fell");
            for kind in [Kind::Notarization, Kind::Nullification] {
                assert!(
                    credited.contains(&kind),
                    "no exit caused by a {kind:?} reply"
                );
            }

            // The filter lifts: finalization resumes, and the open stalled ask closes.
            for inbound in &sim.inbound {
                inbound.pass_votes();
            }
            let resumed = frozen.iter().max().copied().unwrap_or(View::zero()).next();
            sim.finalized(&all, resumed).await;
            sim.wait(Duration::from_secs(60), "the stalled ask closes", |_| {
                open_asks() == 0
            })
            .await;
            sim.check(&[]);
        })
    });
}

#[test]
fn t17_long_stall() {
    long_stall(171, 3);
}

/// The spec's 30 minutes (nightly).
#[test]
#[ignore = "long simulation: nightly"]
fn t17_long_stall_thirty_minutes() {
    long_stall(172, 30);
}
