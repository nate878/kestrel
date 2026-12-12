//! Storage spec, Measurements S4 reports: state proof sizes in both record shapes (M-1) and, at
//! 10⁶ accounts, resident memory, QMDB's disk use and proof build time (M-4).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use commonware_cryptography::{Hasher as _, Sha256};
use commonware_runtime::{Runner as _, Supervisor as _};
use kestrel_execution::state::{Changes, Key, scheme1};
use kestrel_wallet::proof::{Body, StateProof};

use super::{
    KEY_RECORD, MeasuredState, Shape, TempDir, absent, account, build, key_record, layout,
};

/// Accounts, and absent keys, proved in each state.
const SAMPLES: u64 = 1_000;

/// The largest block by changes G1 allows (`MAX_RECEIPTS` × 3 + 256), each a new key record:
/// about 2 MB of values, under G1's 2 MiB entry.
const BLOCK_CHANGES: u64 = 1_465;

/// Where the parent tells the restart measurement its directory, and what it is measuring.
const DIR_VAR: &str = "KESTREL_MEASURE_STATE_DIR";
const LABEL_VAR: &str = "KESTREL_MEASURE_STATE_LABEL";

/// Ordinary blocks applied to measure the state log's growth, each of `PAYMENTS` payments,
/// which update two existing balance leaves each: 300 payments/s in 4 blocks a second.
const ORDINARY_BLOCKS: u64 = 100;
const PAYMENTS: u64 = 75;

/// The restart measurement's test name, for the parent to run it in a process of its own.
const RESTART: &str = "measure::state::restart_at_a_million_accounts";

/// The `s`-th of `n` accounts sampled.
pub(super) fn sample(n: u64, s: u64) -> u64 {
    let digest = Sha256::hash(&[b"sample".as_slice(), &s.to_be_bytes()]);
    u64::from_be_bytes(digest.0[..8].try_into().expect("eight bytes")) % n
}

/// The wallet's encoding of a proof that `key` holds a value (or none), after the wallet
/// verified it against the state root.
pub(super) async fn proof(state: &MeasuredState, key: &Key, present: bool) -> Vec<u8> {
    let qmdb_root = state.root();
    let body = if present {
        let (proof, value) = state.prove_present(key).await.expect("prove present");
        Body::Present { value, proof }
    } else {
        Body::Absent(state.prove_absent(key).await.expect("prove absent"))
    };
    let bytes = StateProof {
        account: key.clone(),
        qmdb_root,
        body,
    }
    .encode()
    .expect("encode");
    let value = StateProof::decode(&bytes)
        .expect("decode")
        .verify(&scheme1(&qmdb_root), key)
        .expect("the wallet verifies it");
    assert_eq!(value.is_some(), present);
    bytes
}

/// The smallest, median and largest of `values`.
fn spread<T: Copy + Ord>(mut values: Vec<T>) -> (T, T, T) {
    values.sort_unstable();
    (
        values[0],
        values[values.len() / 2],
        values[values.len() - 1],
    )
}

/// One state's proof sizes: present (the balance leaf) and absent, smallest, median, largest.
async fn sizes(state: &MeasuredState, accounts: u64) -> [(usize, usize, usize); 2] {
    let mut present = Vec::new();
    let mut missing = Vec::new();
    for s in 0..SAMPLES {
        present.push(
            proof(state, &account(sample(accounts, s)), true)
                .await
                .len(),
        );
        missing.push(proof(state, &absent(s), false).await.len());
    }
    [spread(present), spread(missing)]
}

fn measure_sizes(accounts: &[u64]) {
    println!("| Accounts | Shape | Present (min, median, max) | Absent (min, median, max) |");
    println!("| --- | --- | --- | --- |");
    for &n in accounts {
        for shape in [Shape::Apart, Shape::InLeaf] {
            let dir = TempDir::new("sizes");
            let [p, a] = dir.runner().start(|ctx| async move {
                let state = build(&ctx, "sizes", shape, n).await;
                sizes(&state, n).await
            });
            println!(
                "| {n} | {} | {}, {}, {} | {}, {}, {} |",
                shape.name(),
                p.0,
                p.1,
                p.2,
                a.0,
                a.1,
                a.2
            );
        }
    }
}

/// M-1 at 10⁴ and 10⁶ accounts (10⁷ is not measured: owner, 2026-12-12).
#[test]
#[ignore = "S4 measurement; run by hand (storage spec, Measurements S4 reports)"]
fn measure_state_proof_sizes() {
    measure_sizes(&[10_000, 1_000_000]);
}

/// The files under `dir`, by partition (the first directory below it): their count and bytes,
/// largest first, then the totals.
fn disk_use(dir: &Path) -> (Vec<(String, u64, u64)>, u64, u64) {
    let mut parts = std::collections::BTreeMap::<String, (u64, u64)>::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        for entry in std::fs::read_dir(&path).expect("read a directory") {
            let entry = entry.expect("an entry");
            let meta = entry.metadata().expect("metadata");
            if meta.is_dir() {
                stack.push(entry.path());
                continue;
            }
            let path = entry.path();
            let relative = path.strip_prefix(dir).expect("below the directory");
            let part = relative.components().next().expect("a component");
            let slot = parts
                .entry(part.as_os_str().to_string_lossy().into_owned())
                .or_default();
            slot.0 += 1;
            slot.1 += meta.len();
        }
    }
    let files = parts.values().map(|p| p.0).sum();
    let bytes = parts.values().map(|p| p.1).sum();
    let mut parts: Vec<_> = parts.into_iter().map(|(k, (f, b))| (k, f, b)).collect();
    parts.sort_by_key(|p| std::cmp::Reverse(p.2));
    (parts, files, bytes)
}

fn print_disk(when: &str, dir: &Path) -> u64 {
    let (parts, files, bytes) = disk_use(dir);
    println!("Disk {when}: {files} files, {} MiB", bytes >> 20);
    for (part, files, bytes) in parts.iter().filter(|p| p.2 >= 1 << 20) {
        println!("- {part}: {files} files, {} MiB", bytes >> 20);
    }
    bytes
}

/// Drops `dir`'s files from the page cache (GNU dd's `nocache`, which is POSIX_FADV_DONTNEED),
/// so the next reads come from the drive.
fn evict(dir: &Path) {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        for entry in std::fs::read_dir(&path).expect("read a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let status = Command::new("dd")
                .arg(format!("if={}", path.display()))
                .args(["iflag=nocache", "count=0", "status=none"])
                .status()
                .expect("run dd");
            assert!(status.success(), "dd could not evict {}", path.display());
        }
    }
}

/// A field of `/proc/self/status`, in KiB.
fn status_kib(field: &str) -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("read /proc/self/status");
    let line = status
        .lines()
        .find(|l| l.starts_with(field))
        .expect("the field");
    line.split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .expect("a number of KiB")
}

/// Resident memory now and at its peak since the last reset, in MiB.
fn resident() -> (u64, u64) {
    (status_kib("VmRSS:") / 1_024, status_kib("VmHWM:") / 1_024)
}

/// Starts a new peak at the current resident memory (Linux `clear_refs` 5).
fn reset_peak() {
    std::fs::write("/proc/self/clear_refs", "5").expect("reset the peak resident memory");
}

fn ms(d: Duration) -> String {
    format!("{:.2}", d.as_secs_f64() * 1_000.0)
}

/// Each proof's build time, then the smallest, median, 99th percentile and largest.
async fn timed(state: &MeasuredState, keys: &[Key], present: bool) -> String {
    let mut times = Vec::new();
    for key in keys {
        let start = Instant::now();
        if present {
            state.prove_present(key).await.expect("prove present");
        } else {
            state.prove_absent(key).await.expect("prove absent");
        }
        times.push(start.elapsed());
    }
    times.sort_unstable();
    let p99 = times[times.len() * 99 / 100];
    let (min, median, max) = spread(times);
    format!("{}, {}, {}, {}", ms(min), ms(median), ms(p99), ms(max))
}

/// The restart measurement, in a process of its own, so nothing this process freed is counted.
fn restart(dir: &Path, label: &str) {
    let exe = std::env::current_exe().expect("this test binary");
    let output = Command::new(exe)
        .args(["--exact", RESTART, "--ignored", "--nocapture"])
        .env(DIR_VAR, dir)
        .env(LABEL_VAR, label)
        .output()
        .expect("run the restart measurement");
    print!("{}", String::from_utf8_lossy(&output.stdout));
    assert!(
        output.status.success(),
        "the restart measurement failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// `blocks` ordinary blocks of balance updates to existing accounts.
async fn ordinary(mut state: MeasuredState, blocks: u64) -> MeasuredState {
    for b in 0..blocks {
        let updates: Changes = (0..2 * PAYMENTS)
            .map(|u| {
                let i = sample(1_000_000, 1_000_000 + b * 2 * PAYMENTS + u);
                (account(i), Some(super::filler(b << 32 | u, super::BALANCE)))
            })
            .collect();
        let batch = state.stage(None, &updates).await.expect("stage");
        state = state.apply(batch).await.expect("apply");
    }
    state
}

/// M-4: a state of 10⁶ accounts, keys stored apart, built on the drive `TMPDIR` names. It is
/// restarted as built, which is what the store keeps today, since it never prunes the state.
/// Then ordinary blocks measure the log's growth, and it is restarted again after pruning.
#[test]
#[ignore = "S4 measurement; run by hand on the benchmark drive (storage spec, Measurements S4 reports)"]
fn measure_state_at_a_million_accounts() {
    let dir = TempDir::new("million");
    let built = dir.runner().start(|ctx| async move {
        let start = Instant::now();
        build(&ctx, "million", Shape::Apart, 1_000_000).await;
        start.elapsed()
    });
    println!(
        "Build of 10⁶ accounts (2 × 10⁶ records): {:.1} s",
        built.as_secs_f64()
    );
    print_disk("as built", &dir.0);
    restart(&dir.0, "as built, never pruned");

    let before = disk_use(&dir.0).2;
    dir.runner().start(|ctx| async move {
        let state = MeasuredState::open(ctx.child("state"), &layout("million"))
            .await
            .expect("open");
        drop(ordinary(state, ORDINARY_BLOCKS).await);
    });
    let grown = disk_use(&dir.0).2 - before;
    let updates = ORDINARY_BLOCKS * 2 * PAYMENTS;
    println!(
        "{ORDINARY_BLOCKS} blocks of {PAYMENTS} payments ({updates} balance updates) added {} \
         KiB: {} bytes per update",
        grown >> 10,
        grown / updates
    );

    dir.runner().start(|ctx| async move {
        let state = MeasuredState::open(ctx.child("state"), &layout("million"))
            .await
            .expect("open");
        drop(state.prune().await.expect("prune"));
    });
    print_disk("after pruning", &dir.0);
    restart(&dir.0, "after pruning");
}

/// The restart half of M-4, run only by `measure_state_at_a_million_accounts`.
#[test]
#[ignore = "run by measure_state_at_a_million_accounts in a process of its own"]
fn restart_at_a_million_accounts() {
    let Some(dir) = std::env::var_os(DIR_VAR).map(PathBuf::from) else {
        return;
    };
    let label = std::env::var(LABEL_VAR).expect("a label");
    let runner = commonware_runtime::tokio::Runner::new(
        commonware_runtime::tokio::Config::new().with_storage_directory(dir.clone()),
    );
    runner.start(|ctx| async move {
        let (base, _) = resident();
        evict(&dir);
        reset_peak();
        let start = Instant::now();
        let state = MeasuredState::open(ctx.child("state"), &layout("million"))
            .await
            .expect("open");
        let opened = start.elapsed();
        let (steady, open_peak) = resident();
        println!("Restart, {label}. Process before opening: {base} MiB resident");
        println!(
            "Open from a cold page cache: {:.1} s; peak {open_peak} MiB, then {steady} MiB",
            opened.as_secs_f64()
        );

        let present: Vec<Key> = (0..SAMPLES)
            .map(|s| account(sample(1_000_000, s)))
            .collect();
        let missing: Vec<Key> = (0..SAMPLES).map(absent).collect();
        evict(&dir);
        reset_peak();
        let cold_present = timed(&state, &present, true).await;
        let cold_absent = timed(&state, &missing, false).await;
        let warm_present = timed(&state, &present, true).await;
        let warm_absent = timed(&state, &missing, false).await;
        let (_, proofs_peak) = resident();
        println!("Proof build, ms (min, median, p99, max), {SAMPLES} each:");
        println!("- present, cold page cache: {cold_present}");
        println!("- absent, cold page cache: {cold_absent}");
        println!("- present, warm: {warm_present}");
        println!("- absent, warm: {warm_absent}");
        println!("Peak while proving: {proofs_peak} MiB");

        let block: Changes = (0..BLOCK_CHANGES)
            .map(|i| {
                let record = super::filler(1_000_000 + i, KEY_RECORD);
                (key_record(1_000_000 + i), Some(record))
            })
            .collect();
        reset_peak();
        let start = Instant::now();
        let batch = state.stage(None, &block).await.expect("stage");
        let state = state.apply(batch).await.expect("apply");
        let applied = start.elapsed();
        let (after, block_peak) = resident();
        println!(
            "A block of {BLOCK_CHANGES} new key records: staged and applied in {} ms; peak \
             {block_peak} MiB, then {after} MiB",
            ms(applied)
        );
        drop(state);
    });
}
