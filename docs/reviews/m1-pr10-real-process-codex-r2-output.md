## 1. Verdict — Reject

Both original High findings are fixed. Findings 4 and 5 remain incomplete, and finding 6 introduces a resource-growth problem. The benchmark can still report misleading results.

I verified the attached diff against `git diff 9c88c80...HEAD`, the attached rules and spec, and Commonware at `2a4fd93`. Test execution, Windows behavior and reproduction of the revised benchmark figures are **unverified**.

## 2. Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| **Fixed — #1** | `node/src/run.rs:117–128`, network D6a | Correct and complete. No new fault found. | Both binaries check the marker inside the runtime, before either startup path. Only `NotFound` permits startup. Commonware `runtime/src/storage/hold.rs` and `tokio/runtime.rs:425–489` confirm the directory is held before the root runs. | None. |
| **Fixed — #2** | `cli/src/measure/main.rs:122–137,227–263` | Corruption now stops the validator. No new safety fault found. | Archive errors and undecodable receipts propagate to `Stop::Corrupt`. The root selects the observer against `serve`. Commonware `tokio/runtime.rs:489–502` aborts and drains tasks when the root returns. | None for corruption handling. |
| **Fixed — #3** | `cli/src/load.rs:137,183–188` | Correct and complete. No new fault found. | `File::create_new` refuses existing files atomically, after devnet, genesis and client-key checks. The regression test verifies preservation. | None. |
| **Medium — #4** | `measure/main.rs:219–236`, `scripts/measure.py:440–449` | The new rate includes first sends and uses elapsed window time, but silently undercounts skipped heights. | If the observed tip jumps from 100 to 103, transaction IDs are recorded for 101–103, but only 103 receives a commit timestamp. `committed.get(..., 0)` excludes 101 and 102 entirely. | Reject rate calculations with missing reference-node commit observations, or record every observed height with its observation time. |
| **Medium — #5** | `scripts/measure.py:256–261,465–470,515–520` | Incomplete runs still produce successful summaries. | `nodes_without_the_block` counts missing observations but never invalidates the result. Missing transaction records become `never_committed`. The load is checked before optional sync, with no subsequent check. | Require complete observation coverage for acceptance results and check the load again before summarising. |
| **Medium — #4/#5** | `measure/main.rs:195–204,284–291`, `load.rs:218–235`, `scripts/measure.py:515–520` | Recording failures and buffered tails can still escape detection. | Metrics write errors only print a message. Without `--sync`, Python reads live files immediately after closing the window. Block logs flush periodically and send logs flush on reports or buffer capacity. No final flush acknowledgment exists. | Propagate metrics failures and require all recorders to flush through the window boundary before reading results. |
| **Medium — #6, new** | `cli/src/load.rs:191–203,389–394,439–451` | Retry destinations are now correct, but one stalled funder can cause unbounded queue growth and progressively slower load generation. | `first_send` examines only the front. If that funding never commits, other funders can continue committing and appending indefinitely. Every `fund` call scans the growing queue. Previously stale replacement removed outstanding entries for that funder. | Bound outstanding fundings per sender and select an eligible committed funding without letting one stalled sender block all others. |

No changes weaken quorum, signing durability, signature formats, execution determinism or finalization requirements.

## 3. Missing tests

- Race both measurement startup modes against export interrupted after archive sync.
- Inject archive read errors and malformed receipts, and assert validator shutdown.
- Test throughput with skipped heights, first sends and window boundaries.
- Test missing observations, buffered tails, disk-full failures and load exit during sync.
- Exercise stale replacement where the original wins, plus a permanently stalled funder while others progress.
- Verify partial nonce progress resets `STALE` and equal or older replies do not.

## 4. Anything to simplify

- Parse sent IDs and committed transaction records once for both throughput and latency.
- Replace `Figures.__new__` in `serving()` with a histogram helper.

The measurement review budget is spent. Per `CLAUDE.md`, report these remaining issues to the owner before another round.