## 1. Verdict — Reject

Two High findings violate hard rules. The measurement harness also has correctness gaps that affect confidence in the reported results.

I verified the attached diff against `origin/main...HEAD`, the network spec, and the pinned Commonware source at `2a4fd93`. Test execution, Windows behavior and reproduction of the benchmark figures are **unverified**.

## 2. Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| **High** | `crates/cli/src/measure/main.rs:102–119`, D6a | A moved validator can start during a concurrent export. | `Devnet::node` checks `moved` before acquiring the storage lock. Commonware's `runtime/src/storage/hold.rs` waits for the previous holder. Export can write the archive and crash before deleting the source files. The measuring node then acquires the lock and starts with the original key. The shipped CLI repeats the marker check under the lock at `node.rs:65–74`. | Share the shipped node's under-lock marker check, before either startup path. |
| **High** | `crates/cli/src/measure/main.rs:219–232`, corruption rule | Archive corruption and malformed receipts become missing observations while the validator continues voting. | `retained()` propagates archive read errors through `execution/src/store/archive.rs`. `ids()` converts every error to an empty vector and silently filters undecodable receipts. | Propagate archive and decoding errors to the node's stop path. Distinguish legitimate absence from corruption. |
| **Medium** | `crates/cli/src/load.rs:126–133` | `--times` can truncate an existing file, including validator data. | `File::create` runs before devnet validation and accepts an arbitrary path. Even an invalid invocation can destroy an existing file. | Use exclusive creation with `create_new(true)` after validating the devnet. |
| **Medium** | `scripts/measure.py:246–258,415–425`; `load.rs:228–236` | Reported committed throughput can measure the wrong workload and interval. | The calculation uses the entire load log, including warm-up and optional sync, assumes exactly ten seconds between reports, and counts only original senders' nonce advances. New accounts' committed first sends are excluded. | Count committed load transaction IDs within the measurement window, using actual elapsed time. |
| **Medium** | `scripts/measure.py:246–258,436–456,500–504` | A failed load or incomplete observations can produce a successful benchmark. | Only validators are checked for process exit. Missing `sent` returns `None`. Missing per-node heights silently reduce latency samples. Rust also discards timing-file write and flush errors. | Check load survival, propagate recording failures, and report coverage explicitly. Reject incomplete runs used for acceptance claims. |
| **Medium** | `crates/cli/src/load.rs:367–377,418–438` | A replacement can trigger a first send from an unfunded account. | A stale funding is replaced with a different destination at the same nonce. If the original wins, the replacement's nonce check passes despite its destination receiving nothing. | Reuse the original funding destination on retry, or confirm the funded account before sending. |

The shared `run.rs` refactor preserves the shipped startup ordering. I found no change to quorum, signature verification, deterministic execution, or Commonware's vote-journal barrier. The pinned voter implementation also confirms that `finalization_latency` is leader-only (`simplex/actors/voter/actor.rs:745–754`).

## 3. Missing tests

- Race measurement startup against export interrupted after archive sync but before source removal. Assert neither startup mode votes.
- Inject retained-archive corruption and malformed receipts. Assert the measuring validator stops.
- Verify an existing `--times` file remains unchanged.
- Exercise stale funding replacement where the original commits, and verify that every first send has funding.
- Verify partial progress resets `STALE`, while equal or older nonce replies do not.
- Test throughput and latency summaries with first sends, irregular reports, missing heights, failed load processes and disk-full errors.
- Test short measurement windows with zero or one metrics snapshot. `Figures` currently risks indexing errors or division by zero.

## 4. Anything to simplify

- Share the normal startup path between the shipped and measuring binaries, including the under-lock safety checks.
- Replace `Figures.__new__` in `serving()` with a small histogram function accepting two metric dictionaries.
- Derive throughput and latency from the same committed-ID observations, removing the separate load-log estimate.