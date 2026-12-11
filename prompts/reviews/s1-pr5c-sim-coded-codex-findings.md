# Codex review: S1 PR 5c (#22, #23)

- Reviewer: Codex. It ran the tests and partially reproduced the numbers.
- Prompt: `prompts/reviews/s1-pr5c-sim-coded-codex.md`.
- Saved verbatim below.

## Verdict — approve with fixes

Reviewed PR #22 (`0fbeefc`) and PR #23 (`7aa336a`) together against `main` (`630a4d2`). On Linux with Rust 1.100.1, `cargo test -p kestrel-sim --locked` and `cargo nextest run -p kestrel-sim` each passed 53 tests with 9 nightly tests skipped. `scripts/vendor-check.sh` passed against Commonware `2a4fd93` plus all three patches. The checkout is clean.

**The published measurements reproduced in part.** T5 synced 115 blocks and reported its first new finalization at 3.335 s, matching the reported count and approximately 3.34 s. Sync took **8.044 s in both runs**, versus **11.25 s** reported. T9’s flooded p50/p95/p99 was **398/17,876/26,385 ms**, versus **401/18,879/26,465 ms** reported. The slow validator built five blocks, finalized none, and emitted votes in 26 of 54 views with blocks. The flooder was blocked. T6 reproduced view 41’s nullification with leader 6. The five-minute T10/T11 figures, T6’s manual red check, and Windows/WSL2 behavior are unverified. [Nextest output](/tmp/kestrel-review/nextest.log) · [T5 rerun](/tmp/kestrel-review/t5-repeat.log)

## Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [T9 assertions](/workspace/kestrel/sim/src/scenarios/t09_flooded.rs:83) | The test can pass with repeated timeouts or stalled vote delivery. | The aggregate gap allows 2.5 s and defaults to zero with fewer than two samples. One locally emitted vote suffices, even if no peer receives it. | Measure timeouts per slow-led view and timely vote receipt at honest peers during the flood. |
| High | [B3 check](/workspace/kestrel/sim/src/harness.rs:325) | The coded stack skips B3’s per-release assertion. | Pinned `Marshaled` waits for durable storage before successful certification. Ordinary `verify` waits for the assigned shard. The integration never observes synced bytes at finalize-vote release. | Check durability at release for each coded signer. Check eventual archive repair separately for lagging members. |
| Medium | [T6 B2](/workspace/kestrel/sim/src/scenarios/coded_recovery.rs:114) | The fault models temporary data unavailability. The test kills only the leader and stops checking certification before restart. | All relays and backfill are suppressed. Commonware keeps certification pending after nullification, and a restarted leader can serve a synced candidate from cache. | Identify this case as the availability proxy, add the holder-loss case, and check certification and finalized ancestry after restart. |
| Medium | [Measurement window](/workspace/kestrel/sim/src/coded/run.rs:149) | The percentiles omit reports and deliveries that miss the 10 s tail. | Flooded T9 records 266 finality samples across 49 finalized blocks and six live validators, out of 294 node/block pairs. | Report missing samples and require complete coverage for healthy runs. |
| Medium | [T10/T11](/workspace/kestrel/docs/spec/consensus.md:470) | The report averages each channel across validators. Required comparisons remain pending. | T10 asks for per-validator channel rates and an unpatched control. T11 asks for T3–T6 L3 recovery latency. | Print per-validator rates and keep the deferred cases marked pending. |
| Medium | [T5 B4](/workspace/kestrel/sim/src/scenarios/coded_recovery.rs:43) | The historical target uses only validator 0’s reports. New finality can precede full history delivery. | The test observed new finality at 3.335 s and completed history sync at 8.044 s. | Take the union of pre-join finalizations and clarify whether backfill and new finality may overlap. |
| Low | [Dummy verification](/workspace/kestrel/sim/src/coded/app.rs:131) | The cumulative-count check uses unchecked addition on decoded metadata. | An overflowing parent count panics in the debug profile. Network reachability is unverified. | Use `checked_add` and reject overflow. |

The meter records build-to-report finality and arrival-to-marshal delivery. It counts each expanded peer copy once and excludes the leader’s local shard. The slow validator submitted 7.62 Mbps of shard traffic under a 5 Mbps cap because the transmitter queues bytes. The skip-on window includes the initial 10 s inactivity period. The 3,950-byte transfer is approximate since the keys and fingerprint alone add 1,376 bytes.

The one-epoch configuration is sound for these heights. Against Commonware’s coding fixture, Kestrel raises marshal/resolver mailboxes from 100 to 1,024, the shard mailbox from 10 to 1,024, shard records from 16 to 64, and pending acknowledgments from one to four. Peer buffer and view retention match. The timing effect of those settings is unverified.

## Missing tests

- Kill a coded signer at finalize-vote release and reopen its synced block store.
- Commit the T6 control with relay and backfill enabled.
- Reject truncated, oversized, and overflowing dummy blocks.

## Anything to simplify

- Share the meter-close, tail, and report path between cut and ordinary runs.
