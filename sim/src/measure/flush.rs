//! Signer spec P3 (S5 part 1, decision 0032): A2's flush-latency subcheck, 64 × (append 4 KiB,
//! sync), run 20 times through Commonware's storage on the filesystem `TMPDIR` names. Each run's
//! nearest-rank p99, which is its maximum with 64 samples, is reported against A2's 30 ms. Run it
//! with `TMPDIR` on the filesystem being measured; the development host's consumer SSD is an
//! observation, not a pass bar for other hosts.

use std::time::{Duration, Instant};

use commonware_runtime::{Blob as _, Runner as _, Storage as _, WriteOptions};

use super::TempDir;

/// A2's check: appends per run, bytes per append, and its bar.
const APPENDS: usize = 64;
const APPEND: usize = 4_096;
const BAR: Duration = Duration::from_millis(30);

/// Runs of A2's check.
const RUNS: usize = 20;

/// The `q`th quantile of `sorted`, by the nearest-rank rule.
fn quantile(sorted: &[Duration], q: usize) -> Duration {
    sorted[(sorted.len() * q).div_ceil(100) - 1]
}

fn ms(d: Duration) -> String {
    format!("{:.2}", d.as_secs_f64() * 1_000.0)
}

#[test]
#[ignore = "S5 measurement; run by hand with TMPDIR on the drive being judged (signer spec P3)"]
fn measure_flush_latency() {
    let dir = TempDir::new("flush");
    let runs = dir.runner().start(|ctx| async move {
        let mut runs = Vec::new();
        for run in 0..RUNS {
            let name = format!("run-{run}");
            let (blob, _) = ctx
                .open("flush", name.as_bytes())
                .await
                .expect("open a blob");
            let mut times = Vec::new();
            for i in 0..APPENDS {
                let start = Instant::now();
                blob.write_at(
                    (i * APPEND) as u64,
                    vec![run as u8; APPEND],
                    WriteOptions::default(),
                )
                .await
                .expect("append");
                blob.sync().await.expect("fdatasync");
                times.push(start.elapsed());
            }
            drop(blob);
            times.sort_unstable();
            runs.push(times);
        }
        runs
    });
    let fs = std::process::Command::new("stat")
        .args(["--file-system", "--format=%T"])
        .arg(&dir.0)
        .output()
        .expect("run stat");
    assert!(fs.status.success(), "stat failed on {}", dir.0.display());
    println!(
        "A2's flush subcheck on {} ({}), {RUNS} runs of {APPENDS} × (append {APPEND} B, sync), \
         ms, nearest rank:",
        dir.0.display(),
        String::from_utf8_lossy(&fs.stdout).trim()
    );
    println!(
        "| Run | p50 | p99 (the maximum) | Within {} ms |",
        BAR.as_millis()
    );
    println!("| --- | --- | --- | --- |");
    let mut all = Vec::new();
    for (run, times) in runs.iter().enumerate() {
        let p99 = quantile(times, 99);
        println!(
            "| {run} | {} | {} | {} |",
            ms(quantile(times, 50)),
            ms(p99),
            if p99 <= BAR { "yes" } else { "no" }
        );
        all.extend_from_slice(times);
    }
    all.sort_unstable();
    let passed = runs.iter().filter(|t| quantile(t, 99) <= BAR).count();
    println!(
        "All {} pairs, nearest rank: p50 {}, p99 {}, max {}; {passed} of {RUNS} runs within the bar",
        all.len(),
        ms(quantile(&all, 50)),
        ms(quantile(&all, 99)),
        ms(all[all.len() - 1])
    );
}
