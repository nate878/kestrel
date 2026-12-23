## 1. Verdict — Approve with fixes

The six filters partition the current 24 eligible ignored tests exactly once, with **4, 3, 3, 1, 3, 10** tests respectively, verified statically against the Rust source.

The shortened T8/T10/T11 windows retain the specified checks. The consensus spec prescribes no minimum duration for those scenarios. The required 30-minute T17 test remains nightly through `t17_long_stall_thirty_minutes`, independently of the excluded rebuild-depth measurement.

No production consensus, signing, storage, cryptography or network behavior changes. No hard safety rule is weakened.

## 2. Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `.github/workflows/nightly.yml:218–237` | The filters do not guarantee the claimed exactly-once coverage for future tests. | A new `t10_t11_extra_n13_long_lossy` matches both the faulty-links and extra groups. An unrelated `foo_n13_long_idle` matches both the healthy group and the remainder. | Restrict the first three filters to the `t10_t11_` family and make the regular and extra name prefixes mutually exclusive. |
| Medium | `sim/src/scenarios/t10_t11_measure.rs:313–380` | Adding a scenario to `CORE`, `SPLIT` or `EXTRA` can silently omit its long n=13 run. | Previously `run_all` iterated the sets. Now ten handwritten wrappers independently select entries by display name. `.expect()` detects a stale name but cannot detect a missing wrapper or duplicate selection. | Add a cheap coverage assertion comparing registered n=13 cases against the three sets, including uniqueness. |
| Low | `docs/STATUS.md:17,50–54` | The assertion that every part fits the runner limits is unverified. | Separate processes prevent accumulation between n=13 cases, but do not bound individual peak memory or aggregate shard duration. The faulty-links shard still contains four loaded simulations. | Record measured peak RSS and elapsed time per shard from a completed CI run, or qualify the claim until measured. |

**Pinned Commonware check:** At `2a4fd93`, `consensus/src/simplex/actors/voter/state.rs:337–339,1466–1475` confirms that pruning retains views at or above the active floor. The memory concern is credible. The reported 15.2 GiB peak and its precise attribution remain unverified.

**Failure paths:** Existing crash, durability and recovery checks remain intact. `fail-fast: false` and `--no-fail-fast` improve failure visibility. OOM or the six-hour timeout can still prevent remaining tests in that shard from running. Windows behavior is unchanged. Actual nextest execution, compilation, Clippy and hosted-runner resource consumption are unverified.

## 3. Missing tests

- Check that the six nextest selections are pairwise disjoint and their union equals the eligible ignored-test inventory.
- Check that every n=13 scenario is selected exactly once, with 300 seconds for idle and 200 seconds for loaded cases.
- Add negative cases for overlapping filter names and an unregistered scenario.
- Verify all six shards complete within the hosted runner’s memory and time limits.

No new protocol safety vector or model case is required.

## 4. Anything to simplify

- Use stable scenario identifiers instead of display strings as lookup keys.
- Express shard membership through mutually exclusive prefixes to reduce repeated regex subtraction.
- Keep the separate n=13 test processes. They serve a concrete memory-isolation purpose.