//! T8 (finality on faulty links), T10 (bandwidth) and T11 (finality) on the coded stack
//! (consensus spec "Test plan"; PR 5c). Every figure is a simulation result: the real node
//! (CW's engine, marshal and shard engine) on CW's deterministic runtime and simulated
//! network, with the home link profile (20–60 ms one way, 50 Mbps up). The simulation charges
//! no CPU time (signing, verifying, coding and disk), so these figures are lower bounds for
//! part 2.
//!
//! What is measured, from outside the engine (`meter.rs`):
//! - block finality: from the leader proposing a block (its notarize vote) to each validator's
//!   report of its finalization;
//! - payment-in-wallet proxy: from the client sending a transfer to every member (300 real
//!   transfers a second, `load.rs`) to marshal delivering its finalized block at each validator.
//!   It includes the client's link to the members (decision 0052, D-3). It leaves out the other
//!   hops of a wallet behind a public node: from that node to the leader, and the answer's way
//!   back (one way 20–60 ms each on the home profile);
//! - upload: bytes each validator handed to the network on all five channels, per second.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};

use crate::coded::run::{CHANNELS, Coded, Report, mbps};
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

/// The design's S1 pass bars.
const FINALITY_P50_MS: u64 = 350;
const FINALITY_P99_MS: u64 = 1_000;
const UPLOAD_MBPS: f64 = 25.0;

/// The finality and payment p50 bars (ms) at `n` validators: for plain transfers the design's
/// and decision 0058's, for half first sends decision 0062's (owner).
const fn p50_bars(n: usize, load: Load) -> (u64, u64) {
    match (load.fresh, n <= 7) {
        (false, true) => (FINALITY_P50_MS, 500),
        (false, false) => (FINALITY_P50_MS, 600),
        (true, true) => (400, 600),
        (true, false) => (600, 950),
    }
}

/// The least share of the offered transfers that commit as first sends in a run that offers half.
const FIRST_SENDS_MIN_PERCENT: u64 = 45;

const WARM_UP: Duration = Duration::from_secs(10);
/// Time after the window for its last blocks to finalize everywhere.
const TAIL: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug)]
enum Fault {
    None,
    /// T8: 5% loss and 100–200 ms extra jitter on every link.
    Lossy,
    /// T8 as TCP sees it: the same jitter, each lost copy resent after the link's
    /// retransmission timeout instead of dropped (`coded/retransmit.rs`).
    TcpLike,
    /// T8's loss alone, and its jitter alone: which of the two costs what.
    LossOnly,
    JitterOnly,
    /// One-third of the stake (f of 3f + 1 equal members) cut off for the middle third of the
    /// window, then reconnected.
    Cut,
    /// One validator powered off for the whole window (killed as it opens), with CW's
    /// leader-skip policy on (`Timeouts::HOME.skip`) or off.
    Off {
        skip: bool,
    },
}

/// One measured run: its name, load and fault.
type Run = (&'static str, Load, Fault);

/// The runs T10 and T11 require.
const CORE: &[Run] = &[
    ("loaded healthy", Load::LOADED, Fault::None),
    ("idle healthy", Load::IDLE, Fault::None),
    ("loaded lossy (T8)", Load::LOADED, Fault::Lossy),
    ("loaded lossy, TCP-like (T8)", Load::LOADED, Fault::TcpLike),
    ("loaded 1/3 cut", Load::LOADED, Fault::Cut),
];

/// Upload with half the transfers first sends carrying keys, and finality with one validator
/// powered off, skip policy on and off (owner request for PR 5c).
const EXTRA: &[Run] = &[
    (
        "loaded healthy, half first sends",
        Load::FIRST_SENDS,
        Fault::None,
    ),
    (
        "loaded 1 off, skip on",
        Load::LOADED,
        Fault::Off { skip: true },
    ),
    (
        "loaded 1 off, skip off",
        Load::LOADED,
        Fault::Off { skip: false },
    ),
];

/// T8's loss alone and its jitter alone: which of the two costs what.
const SPLIT: &[Run] = &[
    ("loaded loss only", Load::LOADED, Fault::LossOnly),
    ("loaded jitter only", Load::LOADED, Fault::JitterOnly),
];

/// The member a powered-off run turns off.
const OFF: usize = 1;

struct Measured {
    report: Report,
    /// For `Cut`: per cut member, ms from reconnection to its first finalization of a block
    /// built after it.
    catch_up: Vec<Option<u64>>,
}

fn measure(seed: u64, n: usize, load: Load, fault: Fault, window: Duration) -> Measured {
    let limit = WARM_UP + window + TAIL + Duration::from_secs(120);
    runner(seed, limit).start(|context| async move {
        let profile = match fault {
            Fault::Lossy => Home::lossy(seed),
            Fault::TcpLike => Home::tcp_like(seed),
            Fault::LossOnly => Home::loss_only(seed),
            Fault::JitterOnly => Home::jitter_only(seed),
            Fault::None | Fault::Cut | Fault::Off { .. } => Home::healthy(seed),
        };
        let mut sim = Coded::new(context, Validators::equal(n), profile, load).await;
        if let Fault::Off { skip: false } = fault {
            sim.timeouts.skip = None;
        }
        sim.start_all().await;
        sim.context.sleep(WARM_UP).await;
        if let Fault::Off { .. } = fault {
            sim.kill(OFF).await;
        }
        sim.meter.open(sim.context.current());
        let from = ms(sim.context.current());
        let mut catch_up = Vec::new();
        if let Fault::Cut = fault {
            let cut: Vec<usize> = (1..=sim.validators.f()).collect();
            let third = window / 3;
            sim.context.sleep(third).await;
            sim.profile
                .cut(&sim.oracle, &sim.validators.keys, &cut)
                .await;
            sim.context.sleep(third).await;
            sim.profile
                .heal(&sim.oracle, &sim.validators.keys, &cut)
                .await;
            let healed = ms(sim.context.current());
            sim.context.sleep(window - 2 * third).await;
            let report = sim.finish(from, TAIL).await;
            let after = sim.meter.built_between(healed, u64::MAX);
            for &i in &cut {
                let first = after
                    .iter()
                    .filter_map(|(block, _)| sim.meter.finalized_at(i, block))
                    .min();
                catch_up.push(first.map(|t| t - healed));
            }
            return Measured { report, catch_up };
        }
        sim.context.sleep(window).await;
        Measured {
            report: sim.finish(from, TAIL).await,
            catch_up,
        }
    })
}

/// T10 and T11's failure conditions for a healthy run. The payment bar applies only to a loaded
/// one; everywhere else payment latency is reported, not enforced (owner, 2026-12-11).
fn assert_bars(name: &str, report: &Report, load: Load) {
    assert!(report.final_blocks > 0, "{name}: nothing finalized");
    // Every finalized block is in every percentile, from every member.
    assert!(
        report.complete(),
        "{name}: samples missing: {} finality, {} delivery of {}; unreported (member, view): {:?}",
        report.missing_finality,
        report.missing_delivery,
        report.expected,
        report.unreported
    );
    let certificate = CHANNELS.iter().position(|(_, c)| *c == "certificate");
    assert!(
        report
            .per_validator
            .iter()
            .all(|rates| certificate.is_some_and(|c| rates[c] == 0.0)),
        "{name}: certificate-channel bytes in a healthy run"
    );
    assert!(
        mbps(report.upload_max) <= UPLOAD_MBPS,
        "{name}: upload {:.2} Mbps over {UPLOAD_MBPS}",
        mbps(report.upload_max)
    );
    let (finality_bar, payment_bar) = p50_bars(report.n, load);
    assert!(
        report.finality.p50 <= finality_bar && report.finality.p99 <= FINALITY_P99_MS,
        "{name}: finality p50 {} ms, p99 {} ms",
        report.finality.p50,
        report.finality.p99
    );
    if load.rate > 0 {
        // Every finalized payment is in the percentile, from every member.
        let expected = report.payments * report.live as u64;
        assert!(
            expected > 0 && report.payment.count as u64 == expected,
            "{name}: {} payment samples of {expected}",
            report.payment.count
        );
        assert!(
            report.payment.p50 <= payment_bar,
            "{name}: payment p50 {} ms over {payment_bar} ms",
            report.payment.p50
        );
    }
}

/// Every run of `sets` at `n` validators.
fn run_all(n: usize, window: Duration, sets: &[&[Run]]) {
    let mut lines = Vec::new();
    {
        for &(name, load, fault) in sets.iter().copied().flatten() {
            let seed = 0x5c10 + n as u64;
            let measured = measure(seed, n, load, fault, window);
            let report = &measured.report;
            let name = format!("n={n} {name}");
            let keys = if load.fresh {
                ", half of them first sends carrying keys"
            } else {
                ""
            };
            println!("{name} ({} transfers/s{keys})\n{report}", load.rate);
            if !measured.catch_up.is_empty() {
                println!(
                    "  cut members' catch-up after reconnection (ms): {:?}",
                    measured.catch_up
                );
            }
            // T8: progress continues on every link profile.
            assert!(report.final_blocks > 0, "{name}: nothing finalized");
            // No own vote refused at the vote sender's rate limit on healthy links (0047).
            if matches!(fault, Fault::None) {
                let refused = &report.refused_votes;
                assert!(
                    refused.is_empty(),
                    "{name}: own votes refused at the rate limit: {refused:?}"
                );
            }
            // The load is what the run's name says: about half of what it offers, first sends.
            if load.fresh {
                let (first, offered) = (report.first_sends, load.rate * window.as_secs());
                assert!(
                    first * 100 >= offered * FIRST_SENDS_MIN_PERCENT,
                    "{name}: {first} first sends of {offered} transfers offered"
                );
            }
            // The bars are for healthy links.
            if matches!(fault, Fault::None) {
                assert_bars(&name, report, load);
            }
            if let Fault::Cut = fault {
                assert!(
                    measured.catch_up.iter().all(Option::is_some),
                    "{name}: a cut member never caught up"
                );
            }
            lines.push((
                name,
                report.finality,
                report.payment,
                mbps(report.upload_max),
                (report.views, report.final_blocks),
            ));
        }
    }
    let (plain, first) = (p50_bars(n, Load::LOADED), p50_bars(n, Load::FIRST_SENDS));
    println!(
        "bars: finality p50 <= {} ms, payment p50 <= {} ms ({} and {} with half first sends); finality p99 <= {FINALITY_P99_MS} ms; upload <= {UPLOAD_MBPS} Mbps",
        plain.0, plain.1, first.0, first.1
    );
    for (name, f, p, up, (views, finalized)) in lines {
        println!(
            "{name:28} finality {}/{}/{} ms  payment p50 {} ms  upload max {up:.2} Mbps  views {views} finalized {finalized}",
            f.p50, f.p95, f.p99, p.p50
        );
    }
}

/// A 20 s window per run. Nightly since 6e: the real node takes about 15 minutes per size.
#[test]
#[ignore = "long simulation: nightly (about 15 minutes; owner, #91)"]
fn t10_t11_n7() {
    run_all(7, Duration::from_secs(20), &[CORE, EXTRA]);
}

#[test]
#[ignore = "long simulation: nightly (about 15 minutes; owner, #91)"]
fn t10_t11_n13() {
    run_all(13, Duration::from_secs(20), &[CORE]);
}

/// The nightly runs' window.
const LONG: Duration = Duration::from_secs(300);
/// The window of a loaded nightly run at n = 13. Its memory grows with simulated time, as the
/// members' disks are in RAM: at 300 s the healthy run alone peaked at 15.7 GiB, too near CI's
/// 16 GB.
const LONG_13: Duration = Duration::from_secs(200);
/// The same for the run whose transfers are half first sends, which stores more: at 200 s it
/// peaked at 18.2 GiB (owner's rule for a run over about 14 GiB, 2026-12-22).
const LONG_13_FIRST_SENDS: Duration = Duration::from_secs(150);

/// Nightly: `cargo nextest run -p kestrel-sim --run-ignored only t10_t11`, every run at both
/// sizes: 5 minutes per run at n = 7.
#[test]
#[ignore = "long simulation: nightly"]
fn t10_t11_n7_long() {
    run_all(7, LONG, &[CORE, SPLIT]);
}

#[test]
#[ignore = "long simulation: nightly"]
fn t10_t11_extra_n7_long() {
    run_all(7, LONG, &[EXTRA]);
}

/// One nightly run at n = 13, found by its name. Each is a test of its own, so nextest gives it
/// its own process: in a shared one, memory freed by one run stays with the process and adds to
/// the next run's peak.
fn n13_long(name: &str, window: Duration) {
    let run = [CORE, SPLIT, EXTRA]
        .into_iter()
        .flatten()
        .find(|(run, _, _)| *run == name)
        .expect("a run's name");
    run_all(13, window, &[std::slice::from_ref(run)]);
}

/// A nightly test for each named run, and `N13_LONG`, their names.
macro_rules! n13_long {
    ($($test:ident: $name:literal, $window:expr;)*) => {
        const N13_LONG: &[&str] = &[$($name),*];
        $(
            #[test]
            #[ignore = "long simulation: nightly"]
            fn $test() {
                n13_long($name, $window);
            }
        )*
    };
}

n13_long! {
    t10_t11_n13_long_healthy: "loaded healthy", LONG_13;
    t10_t11_n13_long_idle: "idle healthy", LONG;
    t10_t11_n13_long_lossy: "loaded lossy (T8)", LONG_13;
    t10_t11_n13_long_tcp_like: "loaded lossy, TCP-like (T8)", LONG_13;
    t10_t11_n13_long_cut: "loaded 1/3 cut", LONG_13;
    t10_t11_n13_long_loss_only: "loaded loss only", LONG_13;
    t10_t11_n13_long_jitter_only: "loaded jitter only", LONG_13;
    t10_t11_extra_n13_long_first_sends: "loaded healthy, half first sends", LONG_13_FIRST_SENDS;
    t10_t11_extra_n13_long_skip_on: "loaded 1 off, skip on", LONG_13;
    t10_t11_extra_n13_long_skip_off: "loaded 1 off, skip off", LONG_13;
}

/// Every run has exactly one nightly test at n = 13.
#[test]
fn every_run_has_its_n13_long_test() {
    let mut runs: Vec<&str> = [CORE, SPLIT, EXTRA]
        .into_iter()
        .flatten()
        .map(|(name, _, _)| *name)
        .collect();
    let mut tests = N13_LONG.to_vec();
    runs.sort_unstable();
    tests.sort_unstable();
    assert_eq!(tests, runs);
}
