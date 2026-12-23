## 1. Verdict: Approve with fixes

The new thresholds match decision 0058. Both the assertion and printed summary use the correct validator count. Enforcement remains limited to healthy, loaded, plain-transfer runs. The consensus spec and design reflect both thresholds.

One pre-existing measurement weakness affects the gate being changed. No consensus safety rule is weakened.

## 2. Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `sim/src/scenarios/t10_t11_measure.rs:198–204` | A loaded run with zero payment samples can pass the payment gate. | `report.rs:98–105` converts an empty percentile to zero. `Report::complete()` at lines 146–148 checks block coverage only. Finalizing empty blocks therefore satisfies the payment assertion. | Require `report.payment.count > 0` before comparing p50 in loaded healthy runs. |
| Low | `sim/src/coded/probe.rs:212–216`, `report.rs:42–44` | Missing submission timestamps silently exclude payments from the percentile. | `filter_map` drops unmatched transaction IDs. The report counts transactions separately, so incomplete payment coverage can escape detection even when block coverage is complete. | In healthy loaded runs, require the payment sample count to equal finalized payments multiplied by validator count. Retain the nonzero check. |

Both findings concern the existing measurement path. Neither is introduced by the threshold change.

**Verified:** `load.rs:303–307` records submission before sending over the simulated links. Pinned Commonware `2a4fd93`, `vendor/commonware-consensus/src/marshal/mod.rs:249–270`, distinguishes durable finalized-block delivery from an earlier tip notification. The revised proxy description is consistent with that distinction.

Signing durability, quorum, execution, signature formats, corruption handling and network bounds are unchanged. The diff introduces no persistent writes, network parsing, timeout changes or platform-dependent behavior.

**Unverified:** Nightly results, historical latency measurements, real-wallet latency, Windows/WSL2 execution and Clippy. This was a static review.

## 3. Missing tests

- Verify that 500 ms passes and 501 ms fails at seven validators, and 600 ms passes and 601 ms fails at thirteen.
- Verify that a healthy loaded run with finalized blocks but zero payment samples fails.
- Verify that a missing payment timestamp fails the healthy loaded coverage check.

No new safety vector or model case is required by this diff.

## 4. Anything to simplify

- Keep `payment_p50_ms` as the single source for the assertion and summary. Its behavior above seven validators is explicitly documented in decision 0058.
- No additional configuration, Commonware patch or consensus abstraction is needed.