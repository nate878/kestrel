//! T9 on the coded stack (consensus spec "Test plan"; PR 5c): one member's links are limited
//! to 5 Mbps each way while a Byzantine member floods its download with junk. The chain must
//! continue, the slow member's views must cost at most one timeout each, and its votes must
//! keep flowing. Also reports what a 5 Mbps member can carry at 300 payments/s.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use commonware_p2p::{Recipients, Sender as _};
use commonware_runtime::{Clock as _, Runner as _, Spawner as _, Supervisor as _};

use crate::coded::run::{Coded, mbps};
use crate::coded::votes::Kind;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::{ms, percentile};
use crate::network::{Home, QUOTA, SHARDS};
use kestrel_node::engine::Timeouts;

const SLOW_BYTES_PER_SEC: usize = 5_000_000 / 8;
/// Junk the flooder sends the slow member: 16 KB every 10 ms, about 13 Mbps.
const JUNK: usize = 16 * 1024;
const JUNK_EVERY: Duration = Duration::from_millis(10);

/// What one run found: its summary line, and each of the slow member's votes that reached an
/// honest peer later than one leader timeout, or never: (view, kind, peer, delay in ms).
struct Outcome {
    summary: String,
    late: Vec<(u64, Kind, usize, Option<u64>)>,
}

/// One run with the slow member; `flood` turns the junk on. Asserts every T9 criterion but the
/// timeliness of the slow member's votes, which it returns (see `t9_votes_keep_flowing`).
fn slow_member(flood: bool) -> Outcome {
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

        // The slow member's views cost at most one timeout each, view by view. Round robin, so
        // it leads every n-th view from one it built. At every other honest member, each of
        // those views in the window ends (a certificate reported) at most the certification
        // timeout plus 500 ms after the previous one, and the member sends at most one nullify
        // in it: a second nullify is a second timeout.
        let built = sim.meter.built_between(from, to);
        let n_views = n as u64;
        let residue = sim
            .meter
            .built_between(0, u64::MAX)
            .iter()
            .find(|(_, b)| b.by == slow)
            .map(|(_, b)| b.view % n_views)
            .expect("the slow member led a view");
        let (lo, hi) = (
            built.iter().map(|(_, b)| b.view).min().expect("blocks in the window"),
            built.iter().map(|(_, b)| b.view).max().expect("blocks in the window"),
        );
        let slow_led: Vec<u64> = (lo.max(1)..=hi).filter(|v| v % n_views == residue).collect();
        let others: Vec<usize> = honest.iter().copied().filter(|&i| i != slow).collect();
        let cost_bound = Timeouts::HOME.certification.as_millis() as u64 + 500;
        let (mut worst, mut costs, mut timeouts) = (0, Vec::new(), Vec::new());
        for &v in &slow_led {
            for &i in &others {
                let nullifies = sim.votes.sent(i, v, Kind::Nullify).map_or(0, |(count, _)| count);
                timeouts.push((v, i, nullifies));
                let start = sim.votes.ended_at(i, v - 1);
                let end = sim.votes.ended_at(i, v);
                let cost = start.zip(end).map(|(s, e)| e.saturating_sub(s));
                worst = worst.max(cost.unwrap_or(u64::MAX));
                costs.push((v, i, cost));
            }
        }
        // Its votes keep flowing: every vote it sent in the window's views reached every other
        // honest member within one leader timeout of being sent.
        let vote_bound = Timeouts::HOME.leader.as_millis() as u64;
        let mut delays = Vec::new();
        let mut late = Vec::new();
        for ((view, kind), (_, sent)) in sim.votes.sent_by(slow) {
            if view < lo || view > hi {
                continue;
            }
            for &j in &others {
                match sim.votes.received_at(j, slow, view, kind) {
                    Some(at) => delays.push(at.saturating_sub(sent)),
                    None => late.push((view, kind, j, None)),
                }
                if let Some(at) = sim.votes.received_at(j, slow, view, kind)
                    && at.saturating_sub(sent) > vote_bound
                {
                    late.push((view, kind, j, Some(at - sent)));
                }
            }
        }
        let mut sorted = delays.clone();
        let (d50, d99, dmax) = (
            percentile(&mut sorted, 50).unwrap_or(0),
            percentile(&mut sorted, 99).unwrap_or(0),
            sorted.last().copied().unwrap_or(0),
        );
        let mut slow_views = 0;
        let mut slow_final = 0;
        for (b, built) in &built {
            if built.by == slow {
                slow_views += 1;
                slow_final += usize::from(sim.meter.finalized_at(0, b).is_some());
            }
        }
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
        let most_nullifies = timeouts.iter().map(|t| t.2).max().unwrap_or(0);
        let summary = format!(
            "flood {flood}: finality p50/p95/p99 {}/{}/{} ms; slow member built {slow_views} blocks, {slow_final} finalized; {} slow-led views, longest {worst} ms, most nullifies per member and view {most_nullifies}; its votes reached peers p50/p99/max {d50}/{d99}/{dmax} ms ({} receipts, {} late or missing)",
            report.finality.p50,
            report.finality.p95,
            report.finality.p99,
            slow_led.len(),
            delays.len(),
            late.len(),
        );
        println!(
            "  slow member: built {slow_views} blocks, {slow_final} finalized; voted in {voted_in} of {} views with blocks; shard upload {:.2} Mbps",
            window_views.len(),
            mbps(sim.meter.rate(slow, SHARDS)),
        );
        println!(
            "  slow-led views {slow_led:?}: costs {costs:?}; junk messages accepted by the network {}; flooder blocked by the slow member: {flooder_blocked}",
            delivered.load(Ordering::Relaxed)
        );
        println!("  late or missing votes (view, kind, peer, delay): {late:?}");
        assert!(!slow_led.is_empty(), "no view led by the slow member in the window");
        assert!(
            worst <= cost_bound,
            "a slow-led view cost more than one timeout (or ended unseen): {worst} ms over {cost_bound} ms"
        );
        assert!(
            most_nullifies <= 1,
            "a member timed out more than once in a slow-led view: {timeouts:?}"
        );
        assert!(!delays.is_empty(), "the slow member's votes reached no one");
        sim.check().await;
        Outcome { summary, late }
    })
}

/// The flooded run is T9; the same run without the flood shows how much of the slow member's
/// lag is its 5 Mbps link under load rather than the junk.
#[test]
fn t9_flooded_slow_leader() {
    let flooded = slow_member(true);
    let quiet = slow_member(false);
    println!("T9 summary\n  {}\n  {}", flooded.summary, quiet.summary);
}

/// T9's "votes keep flowing (priority)", as its own check: every vote the slow member sends
/// during the flood reaches every other honest member within one leader timeout.
///
/// Missed in the simulation, so the test is ignored (owner): at 300 payments/s the member's
/// shard relays need about 7.6 Mbps of its 5 Mbps uplink, and its votes wait behind them, with
/// or without the flood (CW's simulated network sends each link's messages in order): 5.5 s
/// late at first, more as the queue grows, and from about 25 s into the flood not before the
/// run ends.
/// When block and shard traffic is paced below the uplink (S1 part 2, CW per-channel quotas)
/// this should pass; then re-enable it.
#[test]
#[ignore = "known: slow validator's votes queue behind shard relays at 5 Mbps; re-enable when S1 part-2 shard pacing lands"]
fn t9_votes_keep_flowing() {
    let flooded = slow_member(true);
    assert!(
        flooded.late.is_empty(),
        "the slow member's votes stopped flowing: {} late or missing, first {:?}, last {:?}",
        flooded.late.len(),
        flooded.late.first(),
        flooded.late.last()
    );
}
