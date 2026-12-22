## 1. Verdict — Approve with fixes

The change implements decision 0056’s intended exception and captures refusals independently of nullify votes. One timing precision issue and a test coverage gap remain.

I verified the relevant voter behavior against Commonware `2a4fd93` and Kestrel’s vendored source. No production consensus, signing, execution, storage or network behavior changes.

## 2. Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `sim/src/coded/probe.rs:111–113,157–177`, `m1_stall_recover.rs:90–95` | Millisecond truncation can excuse a finalization slightly past the deadline. | `meter.rs:24` truncates each timestamp independently. Entry at 1000.1 ms and finalization at 2500.9 ms appear exactly 1500 ms apart. Pinned Commonware `runtime/src/deterministic.rs:391–416` permits jumps to exact timer deadlines, and `p2p/src/simulated/bandwidth.rs:396` computes nanosecond durations. Whether this occurs in the nightly seed is **unverified**. | Retain `SystemTime` for the two new observations and compare their checked elapsed duration directly against `Timeouts::HOME.certification`. Convert to milliseconds only for reporting. |
| Low | `sim/src/scenarios/harness_selftest.rs:135–154`, `m1_stall_recover.rs:100–114` | The tests do not establish that captured refusals actually prevent an otherwise eligible cancellation from being excused. | The harness test checks the first captured view. The predicate test supplies `failed = true` directly. Removing `refused.contains(&view)` would leave both tests passing. | Add a classification test exercising the refusal lookup with a timely finalization, no finalize vote and no nullify vote. |
| Low | `docs/decisions/0042…:4`, `0048…:4` | Earlier decision records are edited despite the repository’s append-only decision rule. | `CLAUDE.md` says numbered records are never rewritten. Both status lines gain retrospective annotations. Decision 0056 already identifies what it supersedes. | Leave the earlier records unchanged. |

### Verified safety and failure paths

- Pinned `voter/actor.rs:879–888` distinguishes a dropped certification receiver from an explicit negative result and emits the exact warning captured by `Refusals`.
- `voter/state.rs:689–698,774–778,951–968` supports the cancellation and delayed-nullification rationale. The separate refusal check is necessary.
- Missing entry, missing finalization, reversed timestamps, late finalization and an observed nullify vote all fail closed in the predicate, subject to the precision finding above.
- The additional maps and set grow with observed simulated views. They introduce no production network-input allocation path or persistent writes.
- Signing durability, quorum, B3, signature formats, deterministic execution and corruption handling remain unchanged. No new crash-at-write paths arise.
- Linux-only resident-memory reporting is unchanged. Windows execution, compilation, Clippy and test results are **unverified**. This was a read-only source review.

## 3. Missing tests

- A refusal without a nullify vote prevents an otherwise timely cancellation from being excused, including when another member logged the refusal.
- A finalization exactly at the deadline passes, and one nanosecond later fails using the actual timestamp representation.
- Exercise the probe-to-classifier path for all three entry reports and ensure duplicate reports preserve the earliest timestamp.
- Extend `refusals_are_captured` to demonstrate capture of multiple distinct refused views, rather than only checking the first.

## 4. Anything to simplify

- `Blocks` and `Refusals` duplicate tracing subscriber boilerplate. Consider sharing the filtering and no-op methods if doing so reduces code without obscuring either capture rule.
- Remove the retrospective decision-record edits and retain supersession solely in 0056.
- Keep the view-wide refusal veto. It is conservative, explicitly approved and avoids a vendored voter patch.