## Verdict — Reject

The measurement harness can silently produce misleading results. Fix the replay and coverage checks before relying on these figures to choose a storage optimization.

I found no change weakening a production safety rule. The shim still calls the real durability operations, and the load writes timestamps before sending. I verified the relevant Linux storage paths against Commonware `2a4fd93`, including `runtime/src/storage/tokio/mod.rs:92–94` and `blob.rs:172,398,663`.

## Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `scripts/measure.py:139–145,489–494` | A requested experiment can silently run without applying its plan. | `--plan` without `--sync-times`, or with `--slow 0`, installs no plan. `planned()` nevertheless accepts matching labels from any node, including unaffected nodes. An earlier prefix can also shadow a later item. | Reject incompatible arguments. Verify each item actually won a match on a replaying node during the window. |
| High | `scripts/measure.py:132–144,462` | Combining `--drive` and `--sync-times` contaminates the drive recording. | The previous `elif` excluded node 0 from replay. Now node 0 both sleeps and performs real drive operations. `drive_times()` exports their combined duration as a fresh recording. | Restore the exclusion or reject the combination. |
| Medium | `scripts/measure.py:269–275,389–399` | A missing final in-window commit can escape coverage checking. | Given heights 4 before opening, 5 inside, 6 missing and 7 after closing, `window_blocks()` returns only height 5. `complete()` accepts it. The post-window witness is available but unused for checking continuity. | Require continuous heights through the first post-window commit. |
| Medium | `scripts/measure.py:475,497–523` | Disk operations per payment use an approximate denominator and a different population. | Operations are selected by wall-clock start across all nodes, while payments come from node 1’s selected heights. The payment count is reconstructed from rounded throughput. One payment in 45 seconds becomes zero. | Pass the exact committed count. Label the wall-clock ratio as an estimate or attribute operations to heights. |
| Medium | `scripts/measure/syncshim.c:59–83,119–135` | Malformed or oversized replay inputs can silently distort results or stall a node. | `atoi` accepts trailing junk, `%u` accepts negative input, a dangling duration at EOF passes, and samples beyond 200,000 per kind are discarded. An excessive wait count drives an unbounded practical loop. | Parse complete bounded records, reject overflow and excess samples, and bound plan counts. |
| Medium | `docs/research/disk-syncs-per-block.md:45–55`, storage G4.5 | Option 1’s stated safety conditions omit recovery of a durable, precreated empty WAL file. | G4.5 requires an extra WAL entry to decode and extend the committed block. Limiting the entry count alone does not establish that recovery accepts an empty precreated file. | Explicitly require distinguishing an unused file from a corrupt entry and testing that crash point before claiming safety. |

## Missing tests

- Missing final in-window height followed by a valid post-window witness.
- Plan without replay, zero delayed nodes, shadowed prefixes and matches exclusively outside the window.
- Real-drive recording combined with replay.
- Negative, truncated, overflowing and over-capacity replay files.
- Exact per-payment accounting at low throughput and with nodes crossing window boundaries.
- Send-time write failure prevents transmission, including a partial write.
- Failed durability syscall preserves its error and cannot become a successful measurement.

## Anything to simplify

- Compute the committed load count once and derive both throughput and disk operations per payment from it.
- Have the shim report applied plan items instead of independently approximating its matching logic in Python.

**Verification limits:** The C syntax check passed. Two Python tests passed, and four were blocked by the read-only environment’s lack of a writable temporary directory. Rust tests, Windows behavior, raw benchmark recordings and all reported reruns are **unverified**. The measurement harness itself is Linux-specific.