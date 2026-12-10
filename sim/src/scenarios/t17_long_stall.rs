//! T17 (L3): a long stall without finalization. n = 7; after minute 1 a test filter drops every
//! finalize vote at every member, so views advance on certified notarizations and
//! nullifications but nothing finalizes. Member `C` is cut off for 10 s every 30 s, so it
//! stalls in many views. Its resolver has at most one fetch open at every sample, so at most
//! one stalled ask; its stalled views only rise, it leaves its stalled view after each cut, and every reply counted for its
//! stalled asks is the certificate its voter left by. Over the run, replies move it on both by
//! notarization and by nullification. After the filter lifts, finalization resumes and the
//! open stalled ask retires.

use std::time::Duration;

use commonware_consensus::simplex::types::Vote;
use commonware_consensus::types::View;
use commonware_runtime::telemetry::metrics::metric_samples;
use commonware_runtime::{Clock as _, Metrics as _, Runner as _};

use crate::committee::Validators;
use crate::harness::{Sim, runner};
use crate::l3::{self, Kind};
use crate::network::Home;

const C: usize = 6;
/// The most fetches `C`'s resolver may hold open at a sample. A stalled ask is a fetch, so this
/// also bounds its stalled asks to one.
const FETCH_BOUND: i64 = 1;

/// `C`'s open resolver fetches: CW's `fetch_pending` plus `fetch_active` gauges.
fn open_fetches(sim: &Sim) -> i64 {
    let encoded = sim.context.encode();
    let node = format!("node=\"{C}\"");
    ["fetch_pending", "fetch_active"]
        .into_iter()
        .flat_map(|name| metric_samples(&encoded, name).collect::<Vec<_>>())
        .filter(|(labels, _)| labels.contains(&node))
        .map(|(_, value)| value.parse::<i64>().expect("gauge"))
        .sum()
}

fn long_stall(seed: u64, minutes: u64) {
    l3::with_l3(true, || {
        runner(seed, Duration::from_secs(minutes * 60 + 600)).start(|context| async move {
            let mut sim = Sim::new(context, Validators::equal(7), Home::healthy(seed)).await;
            let all: Vec<usize> = (0..7).collect();
            let keys = sim.validators.keys.clone();
            sim.start_all().await;
            sim.context.sleep(Duration::from_secs(60)).await;
            for inbound in &sim.inbound {
                inbound.drop_votes(|_, vote| matches!(vote, Vote::Finalize(_)));
            }
            let (mut stalls, mut recoveries) = (Vec::new(), Vec::new());
            let drain = |stalls: &mut Vec<_>, recoveries: &mut Vec<_>| {
                let (s, r) = l3::drain();
                stalls.extend(s.into_iter().filter(
                    |s: &commonware_consensus::simplex::kestrel_test::Stall| {
                        s.signer == Some(C as u32)
                    },
                ));
                recoveries.extend(r);
            };
            drain(&mut stalls, &mut recoveries);
            sim.context.sleep(Duration::from_secs(2)).await;
            let frozen: Vec<View> = all.iter().map(|&i| sim.last_finalized(i)).collect();

            let mut most = 0;
            let second = Duration::from_secs(1);
            for cycle in 0..(minutes - 1) * 2 {
                sim.profile.cut(&sim.oracle, &keys, &[C]).await;
                for _ in 0..10 {
                    sim.context.sleep(second).await;
                    most = most.max(open_fetches(&sim));
                }
                sim.profile.heal(&sim.oracle, &keys, &[C]).await;
                drain(&mut stalls, &mut recoveries);
                let stalled = stalls.iter().map(|s| s.view).max().map(View::new);
                for _ in 0..20 {
                    sim.context.sleep(second).await;
                    most = most.max(open_fetches(&sim));
                }
                if let Some(stalled) = stalled {
                    assert!(
                        sim.voted_view(C) > stalled,
                        "cycle {cycle}: never left {stalled}"
                    );
                }
            }
            eprintln!("t17: at most {most} open fetches");
            assert!(most <= FETCH_BOUND, "{most} open fetches at a sample");
            let now: Vec<View> = all.iter().map(|&i| sim.last_finalized(i)).collect();
            assert_eq!(now, frozen, "finalized while finalize votes were dropped");

            // Stalled views only rise; every counted reply moved the voter.
            drain(&mut stalls, &mut recoveries);
            assert!(
                stalls.windows(2).all(|w| w[0].view <= w[1].view),
                "stalls fell"
            );
            let (kinds, uncorrelated) = l3::correlate(&sim, C, &recoveries);
            assert!(uncorrelated.is_empty(), "{uncorrelated:?}");
            for kind in [Kind::Notarization, Kind::Nullification] {
                assert!(
                    kinds.iter().any(|(_, k)| *k == kind),
                    "never left by {kind:?}"
                );
            }

            // The filter lifts: finalization resumes, and the open stalled ask retires.
            for inbound in &sim.inbound {
                inbound.pass_votes();
            }
            let resumed = frozen.iter().max().copied().unwrap_or(View::zero()).next();
            sim.finalized(&all, resumed).await;
            sim.wait(Duration::from_secs(60), "the stalled ask retires", |sim| {
                open_fetches(sim) == 0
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
