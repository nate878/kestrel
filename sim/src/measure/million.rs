//! Storage spec, Measurements S4 reports (M-4): a state of 10⁶ accounts, keys stored apart, on
//! the filesystem `TMPDIR` names. On a drive, each cold sample starts with none of the state's
//! files in Linux's page cache; on tmpfs (RAM mode) the files stay resident and only warm
//! figures are taken. Each restart runs in a child process of this test binary, so nothing the
//! parent freed is counted. On one committed state, the parent runs:
//! 1. an open-only child as built: never pruned, as the store keeps it today (F5);
//! 2. QMDB's prune, then an open-only child;
//! 3. a child that builds proofs: on a drive each of `COLD` after an eviction, with QMDB open,
//!    then warm;
//! 4. ordinary blocks, for the state log's growth per balance update;
//! 5. a child that stages and applies a near-cap batch on the pruned state after those blocks:
//!    G1's largest change and receipt counts, with as many new key records as keep the block's
//!    WAL entry within its cap.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use commonware_runtime::{Runner as _, Supervisor as _, tokio};
use kestrel_execution::state::{Changes, Key, Record, record_key};
use kestrel_execution::store::{Block, MAX_CHANGES, MAX_ENTRY_BYTES, MAX_RECEIPTS};
use kestrel_protocol::receipts::Receipt;

use super::state::{SAMPLES, sample, spread};
use super::{
    BALANCE, Fields, KEY_RECORD, MeasuredState, Shape, TempDir, absent, account, build, filler,
    header, key_record, layout, leaf,
};

const ACCOUNTS: u64 = 1_000_000;
const PREFIX: &str = "million";

/// Proofs of each kind built one at a time, each after an eviction.
const COLD: u64 = 100;

/// Ordinary blocks for the log's growth, each of `PAYMENTS` payments updating two existing
/// balance leaves: 300 payments a second in 4 blocks a second.
const ORDINARY_BLOCKS: u64 = 100;
const PAYMENTS: u64 = 75;

/// What the parent tells a child: the directory, the phase and a label for its report.
const DIR_VAR: &str = "KESTREL_MEASURE_DIR";
const PHASE_VAR: &str = "KESTREL_MEASURE_PHASE";
const LABEL_VAR: &str = "KESTREL_MEASURE_LABEL";
const CHILD: &str = "measure::million::million_child";

/// Every file under `dir`, with its partition (the directory below `dir` it is in) and length.
fn files(dir: &Path) -> Vec<(String, PathBuf, u64)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        for entry in std::fs::read_dir(&path).expect("read a directory") {
            let entry = entry.expect("an entry");
            let meta = entry.metadata().expect("metadata");
            let path = entry.path();
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let part = path
                .strip_prefix(dir)
                .expect("below the directory")
                .components()
                .next()
                .expect("a component")
                .as_os_str()
                .to_string_lossy()
                .into_owned();
            out.push((part, path, meta.len()));
        }
    }
    out
}

fn paths(dir: &Path) -> Vec<PathBuf> {
    files(dir).into_iter().map(|(_, path, _)| path).collect()
}

/// The bytes of the state log's partitions (its data and offsets), and of every file.
fn log_and_total(dir: &Path) -> (u64, u64) {
    let files = files(dir);
    let log = files
        .iter()
        .filter(|(part, ..)| part.starts_with(&format!("{PREFIX}-state-log")))
        .map(|(.., len)| len)
        .sum();
    (log, files.iter().map(|(.., len)| len).sum())
}

fn print_disk(when: &str, dir: &Path) {
    let mut parts = BTreeMap::<String, (u64, u64)>::new();
    for (part, _, len) in files(dir) {
        let slot = parts.entry(part).or_default();
        slot.0 += 1;
        slot.1 += len;
    }
    let files: u64 = parts.values().map(|p| p.0).sum();
    let bytes: u64 = parts.values().map(|p| p.1).sum();
    println!("Disk {when}: {files} files, {} MiB", bytes >> 20);
    for (part, (files, bytes)) in parts {
        println!("- {part}: {files} files, {} KiB", bytes >> 10);
    }
}

/// The bytes of `paths` in the page cache (util-linux `fincore`).
fn cached(paths: &[PathBuf]) -> u64 {
    let output = Command::new("fincore")
        .args(["--bytes", "--noheadings", "--output", "RES"])
        .args(paths)
        .output()
        .expect("run fincore");
    assert!(output.status.success(), "fincore failed");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|l| l.trim().parse::<u64>().expect("a byte count"))
        .sum()
}

/// Whether `dir` is on tmpfs, whose files cannot leave the page cache.
fn in_ram(dir: &Path) -> bool {
    let output = Command::new("stat")
        .args(["--file-system", "--format=%T"])
        .arg(dir)
        .output()
        .expect("run stat");
    assert!(output.status.success(), "stat failed on {}", dir.display());
    String::from_utf8_lossy(&output.stdout).trim() == "tmpfs"
}

/// Pages Linux has swapped in and out since boot (`/proc/vmstat` `pswpin`, `pswpout`). tmpfs
/// pages can be swapped, so a run in RAM counts only if neither moves. zswap can swap a page
/// without moving them, so each phase also checks that every file is wholly resident.
fn swap_events() -> (u64, u64) {
    let vmstat = std::fs::read_to_string("/proc/vmstat").expect("read /proc/vmstat");
    let count = |name: &str| {
        vmstat
            .lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix(' '))
            .and_then(|v| v.trim().parse::<u64>().ok())
            .expect("a vmstat counter")
    };
    (count("pswpin"), count("pswpout"))
}

/// Whether swap is configured (`/proc/swaps` lists a device).
fn swap_on() -> bool {
    let swaps = std::fs::read_to_string("/proc/swaps").expect("read /proc/swaps");
    swaps.lines().count() > 1
}

/// In RAM, fails unless every byte of every file under `dir` is in the page cache: a tmpfs page
/// that was swapped out, to a device or to zswap, is not.
fn assert_resident(dir: &Path, when: &str) {
    if !in_ram(dir) {
        return;
    }
    let paths = paths(dir);
    let output = Command::new("fincore")
        .args(["--bytes", "--noheadings", "--output", "RES,SIZE"])
        .args(&paths)
        .output()
        .expect("run fincore");
    assert!(output.status.success(), "fincore failed");
    let short: u64 = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|l| {
            let mut v = l
                .split_whitespace()
                .map(|x| x.parse::<u64>().expect("bytes"));
            let (res, size) = (v.next().expect("RES"), v.next().expect("SIZE"));
            size.saturating_sub(res)
        })
        .sum();
    assert_eq!(short, 0, "{short} bytes of the state not resident {when}");
}

/// Syncs each file and asks Linux to drop it from the page cache (GNU dd's `nocache`, which is
/// POSIX_FADV_DONTNEED), until `fincore` finds none of it cached: a sample is taken only then.
fn evict(paths: &[PathBuf]) {
    for _ in 0..3 {
        for path in paths {
            File::open(path)
                .and_then(|f| f.sync_all())
                .expect("sync a file");
            let status = Command::new("dd")
                .arg(format!("if={}", path.display()))
                .args(["iflag=nocache", "count=0", "status=none"])
                .status()
                .expect("run dd");
            assert!(status.success(), "dd could not evict {}", path.display());
        }
        if cached(paths) == 0 {
            return;
        }
    }
    let left = cached(paths);
    assert_eq!(
        left, 0,
        "{left} bytes stay in the page cache after three evictions"
    );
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
pub(crate) fn resident() -> (u64, u64) {
    (status_kib("VmRSS:") / 1_024, status_kib("VmHWM:") / 1_024)
}

/// Starts a new peak at the current resident memory (Linux `clear_refs` 5).
pub(crate) fn reset_peak() {
    std::fs::write("/proc/self/clear_refs", "5").expect("reset the peak resident memory");
}

/// The smallest, median, 99th percentile and largest, in ms.
fn summary(mut times: Vec<Duration>) -> String {
    times.sort_unstable();
    let p99 = times[(times.len() * 99).div_ceil(100) - 1];
    let ms = |d: Duration| format!("{:.2}", d.as_secs_f64() * 1_000.0);
    let (min, median, max) = spread(times);
    format!("{}, {}, {}, {}", ms(min), ms(median), ms(p99), ms(max))
}

/// The time to prove `account`'s balance leaf, or its absence.
async fn prove(state: &MeasuredState, account: &Key, present: bool) -> Duration {
    let key = &record_key(Record::Balance, account);
    let start = Instant::now();
    if present {
        state.prove_present(key).await.expect("prove present");
    } else {
        state.prove_absent(key).await.expect("prove absent");
    }
    start.elapsed()
}

async fn open(ctx: &tokio::Context) -> MeasuredState {
    MeasuredState::open(ctx.child("state"), &layout(PREFIX))
        .await
        .expect("open")
}

/// A near-cap block: G1's largest receipt and change counts, with as many of the changes new key
/// records (the rest balance updates) as keep its WAL entry within `MAX_ENTRY_BYTES`. Only its
/// changes are timed, through QMDB; its header's roots are filler. Returns it and its key
/// records.
fn near_cap() -> (Block, usize) {
    let receipts: Vec<Receipt> = (0..MAX_RECEIPTS as u64)
        .map(|j| {
            let seed = filler(j, 32);
            core::array::from_fn(|k| if k == 0 { 0x01 } else { seed[k % 32] })
        })
        .collect();
    let block = |records: usize| {
        let changes: Changes = (0..MAX_CHANGES as u64)
            .map(|i| {
                if (i as usize) < records {
                    let n = ACCOUNTS + i;
                    (key_record(n), Some(filler(n, KEY_RECORD)))
                } else {
                    (leaf(i), Some(filler(i << 20, BALANCE)))
                }
            })
            .collect();
        assert_eq!(changes.len(), MAX_CHANGES);
        Block {
            header: header(&Fields {
                height: 1,
                ..Fields::default()
            }),
            changes,
            receipts: receipts.clone(),
        }
    };
    // The most key records that fit: the entry grows with each one.
    let (mut fits, mut over) = (0, MAX_CHANGES + 1);
    while over - fits > 1 {
        let mid = (fits + over) / 2;
        if block(mid).entry_bytes() <= MAX_ENTRY_BYTES {
            fits = mid;
        } else {
            over = mid;
        }
    }
    let full = block(fits);
    assert!(full.entry_bytes() <= MAX_ENTRY_BYTES);
    (full, fits)
}

/// A restart, timed, with resident memory: on a drive from a page cache holding none of the
/// state's files; in RAM with all of them.
async fn open_phase(ctx: tokio::Context, dir: &Path, label: &str) {
    let (base, _) = resident();
    let paths = paths(dir);
    let mode = if in_ram(dir) {
        format!("in RAM (tmpfs, {} KiB resident)", cached(&paths) >> 10)
    } else {
        evict(&paths);
        "from the drive, none of its files in the page cache".to_owned()
    };
    reset_peak();
    let start = Instant::now();
    let state = open(&ctx).await;
    let opened = start.elapsed();
    let (steady, peak) = resident();
    println!(
        "Restart, {label}, {mode}: open in {:.1} s; {base} MiB resident before, peak {peak} \
         MiB, then {steady} MiB",
        opened.as_secs_f64()
    );
    drop(state);
}

/// Proofs with resident memory: on a drive first `COLD` of each kind, each after an eviction
/// with QMDB open; then warm.
async fn proofs_phase(ctx: tokio::Context, dir: &Path, label: &str) {
    let state = open(&ctx).await;
    let paths = paths(dir);
    let ram = in_ram(dir);
    reset_peak();
    println!("Proof build, {label}, ms (min, median, p99, max):");
    for (kind, present) in [("present", true), ("absent", false)] {
        let keys: Vec<Key> = (0..COLD)
            .map(|s| {
                if present {
                    account(sample(ACCOUNTS, s))
                } else {
                    absent(s)
                }
            })
            .collect();
        if ram {
            println!("- {kind}: no cold series in RAM");
        } else {
            let mut times = Vec::new();
            for key in &keys {
                evict(&paths);
                times.push(prove(&state, key, present).await);
            }
            println!(
                "- {kind}, {COLD}, each with none of the state's files in Linux's page cache \
                 (QMDB open): {}",
                summary(times)
            );
        }
        let keys: Vec<Key> = (0..SAMPLES)
            .map(|s| {
                if present {
                    account(sample(ACCOUNTS, SAMPLES + s))
                } else {
                    absent(SAMPLES + s)
                }
            })
            .collect();
        for key in &keys {
            prove(&state, key, present).await;
        }
        let mut times = Vec::new();
        for key in &keys {
            times.push(prove(&state, key, present).await);
        }
        println!("- {kind}, {SAMPLES} warm: {}", summary(times));
    }
    let (_, proofs_peak) = resident();
    println!("Peak while proving: {proofs_peak} MiB");
    drop(state);
}

/// A near-cap batch staged and applied through QMDB, with resident memory.
async fn batch_phase(ctx: tokio::Context) {
    let state = open(&ctx).await;
    let (block, records) = near_cap();
    reset_peak();
    let start = Instant::now();
    let batch = state.stage(None, &block.changes).await.expect("stage");
    let state = state.apply(batch).await.expect("apply");
    let applied = start.elapsed();
    let (after, peak) = resident();
    println!(
        "A near-cap batch ({MAX_CHANGES} changes, {records} of them new key records; the \
         block's entry {} bytes of {MAX_ENTRY_BYTES}): state staging and application in {:.1} \
         ms; peak {peak} MiB, then {after} MiB",
        block.entry_bytes(),
        applied.as_secs_f64() * 1_000.0
    );
    drop(state);
}

fn child(dir: &Path, phase: &str, label: &str) {
    let exe = std::env::current_exe().expect("this test binary");
    let output = Command::new(exe)
        .args(["--exact", CHILD, "--ignored", "--nocapture"])
        .env(DIR_VAR, dir)
        .env(PHASE_VAR, phase)
        .env(LABEL_VAR, label)
        .output()
        .expect("run a child measurement");
    print!("{}", String::from_utf8_lossy(&output.stdout));
    assert!(
        output.status.success(),
        "the child measurement failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// `ORDINARY_BLOCKS` blocks of balance updates to existing accounts, and how many updates they
/// made: a key sampled twice in a block is one update.
async fn ordinary(mut state: MeasuredState) -> (MeasuredState, u64) {
    let mut made = 0;
    for b in 0..ORDINARY_BLOCKS {
        let updates: Changes = (0..2 * PAYMENTS)
            .map(|u| {
                let i = sample(ACCOUNTS, 2 * SAMPLES + b * 2 * PAYMENTS + u);
                (leaf(i), Some(filler(b << 32 | u, BALANCE)))
            })
            .collect();
        made += updates.len() as u64;
        let batch = state.stage(None, &updates).await.expect("stage");
        state = state.apply(batch).await.expect("apply");
    }
    (state, made)
}

/// M-4. Run with `TMPDIR=/dev/shm` (tmpfs) and nothing compiling: the result is the run in RAM
/// (owner, 2026-12-12), and it fails if Linux swaps any page out meanwhile. A drive gives
/// observations only.
#[test]
#[ignore = "S4 measurement; run by hand with TMPDIR on tmpfs (storage spec, Measurements S4 reports)"]
fn measure_state_at_a_million_accounts() {
    let swaps = swap_events();
    let dir = TempDir::new(PREFIX);
    let built = dir.runner().start(|ctx| async move {
        let start = Instant::now();
        build(&ctx, PREFIX, Shape::Apart, ACCOUNTS).await;
        start.elapsed()
    });
    println!(
        "Build of 10⁶ accounts (2 × 10⁶ records): {:.1} s",
        built.as_secs_f64()
    );
    let mode = if in_ram(&dir.0) {
        "in RAM (tmpfs)"
    } else {
        "on a drive"
    };
    println!("Files {mode}; sizes are logical file lengths");
    print_disk("as built", &dir.0);
    child(&dir.0, "open", "as built, never pruned");

    dir.runner().start(|ctx| async move {
        drop(open(&ctx).await.prune().await.expect("prune"));
    });
    print_disk("after QMDB's prune of the same state", &dir.0);
    child(&dir.0, "open", "the same state, pruned");
    child(&dir.0, "proofs", "pruned");

    let (log, total) = log_and_total(&dir.0);
    let updates = dir.runner().start(|ctx| async move {
        let (state, updates) = ordinary(open(&ctx).await).await;
        drop(state);
        updates
    });
    let (log_after, total_after) = log_and_total(&dir.0);
    println!(
        "{ORDINARY_BLOCKS} blocks of {PAYMENTS} payments ({updates} balance updates) on the \
         pruned state: the state log grew {} bytes per update, every file {} bytes per update",
        (log_after - log) / updates,
        (total_after - total) / updates
    );
    child(&dir.0, "batch", "");
    if in_ram(&dir.0) {
        assert_eq!(swap_events(), swaps, "Linux swapped during a run in RAM");
        println!(
            "Swap {}: pswpin and pswpout did not move, and every file was wholly resident at the \
             start and end of each phase",
            if swap_on() { "on" } else { "off" }
        );
    }
}

/// A phase of M-4 in a process of its own; run only by `measure_state_at_a_million_accounts`.
#[test]
#[ignore = "run by measure_state_at_a_million_accounts in a process of its own"]
fn million_child() {
    let Some(dir) = std::env::var_os(DIR_VAR).map(PathBuf::from) else {
        return;
    };
    let phase = std::env::var(PHASE_VAR).expect("a phase");
    let label = std::env::var(LABEL_VAR).expect("a label");
    let check = dir.clone();
    assert_resident(&check, "as the phase starts");
    let runner = tokio::Runner::new(tokio::Config::new().with_storage_directory(dir.clone()));
    runner.start(|ctx| async move {
        match phase.as_str() {
            "open" => open_phase(ctx, &dir, &label).await,
            "proofs" => proofs_phase(ctx, &dir, &label).await,
            "batch" => batch_phase(ctx).await,
            other => unreachable!("no phase {other}"),
        }
    });
    assert_resident(&check, "as the phase ends");
}
