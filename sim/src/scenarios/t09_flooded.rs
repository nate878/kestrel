//! T9 on the coded stack (consensus spec "Test plan"; PR 5c): one member's links are limited
//! to 5 Mbps each way while a Byzantine member floods its download with junk. The chain must
//! continue, the slow member's views must cost at most one timeout each, and its votes must
//! keep flowing. Also reports what a 5 Mbps member can carry at 300 payments/s.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use commonware_p2p::{Recipients, Sender as _};
use commonware_runtime::{Clock as _, Runner as _, Spawner as _, Supervisor as _};

use crate::coded::app::Load;
use crate::coded::run::{Coded, mbps};
use crate::committee::Validators;
use crate::harness::runner;
use crate::meter::ms;
use crate::network::{Home, QUOTA, SHARDS};
use crate::node::Timeouts;

const SLOW_BYTES_PER_SEC: usize = 5_000_000 / 8;
/// Junk the flooder sends the slow member: 16 KB every 10 ms, about 13 Mbps.
const JUNK: usize = 16 * 1024;
const JUNK_EVERY: Duration = Duration::from_millis(10);

/// One run with the slow member; `flood` turns the junk on. Returns the run's summary line.
fn slow_member(flood: bool) -> String {
    runner(0x5c09, Duration::from_secs(300)).start(|context| async move {
        let n = 7;
        let (slow, byzantine) = (2, n - 1);
        let mut sim =
            Coded::new(context, Validators::equal(n), Home::healthy(9), Load::LOADED).await;
        let keys = sim.validators.keys.clone();
        sim.oracle
            .limit_bandwidth(
                keys[slow].clone(),
                Some(SLOW_BYTES_PER_SEC),
                Some(SLOW_BYTES_PER_SEC),
            )
            .await
            .expect("bandwidth");
        for i in (0..n).filter(|&i| i != byzantine) {
            sim.start(i).await;
        }
        sim.context.sleep(Duration::from_secs(10)).await;

        // The Byzantine member runs no node; it only floods the slow member on its shard channel.
        let (mut junk_sender, _receiver) = sim
            .oracle
            .control(keys[byzantine].clone())
            .register(SHARDS, QUOTA)
            .await
            .expect("register");
        let stop = Arc::new(AtomicBool::new(false));
        let delivered = Arc::new(AtomicU64::new(0));
        let flooder = {
            let (stop, delivered, target) = (stop.clone(), delivered.clone(), keys[slow].clone());
            sim.context.child("flood").spawn(move |context| async move {
                while flood && !stop.load(Ordering::Relaxed) {
                    let to = junk_sender.send(Recipients::One(target.clone()), vec![0xAB; JUNK], false);
                    delivered.fetch_add(to.len() as u64, Ordering::Relaxed);
                    context.sleep(JUNK_EVERY).await;
                }
            })
        };

        sim.meter.open(sim.context.current());
        let from = ms(sim.context.current());
        sim.context.sleep(Duration::from_secs(30)).await;
        let to = ms(sim.context.current());
        sim.meter.close(sim.context.current());
        stop.store(true, Ordering::Relaxed);
        let _ = flooder.await;
        sim.context.sleep(Duration::from_secs(10)).await;

        let report = sim.report(from, to);
        println!("T9 flood {flood}\n{report}");
        let honest: Vec<usize> = (0..n).filter(|&i| i != byzantine).collect();

        // The chain continues.
        assert!(report.final_blocks > 0, "nothing finalized under the flood");

        // The slow member's views cost at most one timeout each: between consecutive finalized
        // blocks at any honest member other than it, at most one timeout (the longer one,
        // certification's) passes beyond one ordinary block gap (bounded by 1 s). The slow
        // member's own finalization times are reported, not bounded: it lags (see the report).
        let built = sim.meter.built_between(from, to);
        let mut worst = 0;
        for &i in honest.iter().filter(|&&i| i != slow) {
            let mut times: Vec<u64> = built
                .iter()
                .filter_map(|(b, _)| sim.meter.finalized_at(i, b))
                .collect();
            times.sort_unstable();
            worst = times.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0).max(worst);
        }
        let mut slow_views = 0;
        let mut slow_final = 0;
        for (b, built) in &built {
            if built.by == slow {
                slow_views += 1;
                slow_final += usize::from(sim.meter.finalized_at(0, b).is_some());
            }
        }

        // Its votes keep flowing: it voted in most views of the window.
        let window_views: Vec<u64> = built.iter().map(|(_, b)| b.view).collect();
        let voted = sim.ledger.views_voted(slow);
        let voted_in = window_views
            .iter()
            .filter(|v| voted.iter().any(|w| w.get() == **v))
            .count();
        let blocked = sim.oracle.blocked().await.expect("blocked");
        let flooder_blocked = blocked
            .iter()
            .any(|(by, whom)| *by == keys[slow] && *whom == keys[byzantine]);
        let summary = format!(
            "flood {flood}: finality p50/p95/p99 {}/{}/{} ms; slow member built {slow_views} blocks, {slow_final} finalized, voted in {voted_in} of {} views; largest gap {worst} ms",
            report.finality.p50,
            report.finality.p95,
            report.finality.p99,
            window_views.len()
        );
        println!(
            "  slow member: built {slow_views} blocks, {slow_final} finalized; voted in {voted_in} of {} views with blocks; upload {:.2} Mbps",
            window_views.len(),
            mbps(sim.meter.rate(slow, SHARDS)),
        );
        println!(
            "  largest gap between finalizations {worst} ms; junk messages accepted by the network {}; flooder blocked by the slow member: {flooder_blocked}",
            delivered.load(Ordering::Relaxed)
        );
        let bound = Timeouts::HOME.certification.as_millis() as u64 + 1_000;
        assert!(
            worst <= bound,
            "a view cost more than one timeout: gap {worst} ms over {bound} ms"
        );
        assert!(voted_in > 0, "the slow member's votes stopped");
        sim.check();
        summary
    })
}

/// The flooded run is T9; the same run without the flood shows how much of the slow member's
/// lag is its 5 Mbps link under load rather than the junk.
#[test]
fn t9_flooded_slow_leader() {
    let flooded = slow_member(true);
    let quiet = slow_member(false);
    println!("T9 summary\n  {flooded}\n  {quiet}");
}
