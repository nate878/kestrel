## Verdict — Approve with fixes

The proposed bound is correct. I independently recalculated **70,614,722 bytes**, below 80 MiB, and verified the transport mechanics against Commonware `2a4fd93e2253748188ebcb17fe6ce9e4d7eff7bc`.

No hard rule is weakened. The remaining issues concern precise failure semantics and what the tests establish. Decision 0057’s recommendation to defer the patch remains reasonable.

## Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `consensus.md:353–354`, N1 | The unconditional connection-survival and no-panic wording exceeds Commonware’s guarantees. | CW `authenticated/channels.rs:58–62` asserts the network maximum on send. `lookup/actors/peer/actor.rs:154–167` terminates reception on decoding errors before `deliver`. | Restrict N1 to valid transport envelopes with payload length `channel_limit < len ≤ MAX_MESSAGE`. Preserve existing network-limit and malformed-envelope handling explicitly. |
| Medium | `network.md:56`, C2 | The integration test lacks a bounded failure condition. A broken registration, disconnected peer or permanently missing final frame can leave it retrying or waiting indefinitely. | CW `authenticated/throttle.rs:32–43` increments the received counter **before** waiting for rate admission. Three receipts alone cannot establish completed delivery. | Give the entire test a deadline. Require the expected final payload on the same connection, with distinct payload markers and an exact per-peer, per-channel counter delta. |
| Medium | `network.md:24,40–41,52,55` | The two-limit channels have ambiguous enforcement semantics. Counting at the larger limit is specified, but accepting requests above their smaller limit before queueing is implicit. | CW `authenticated/data.rs:7–16` exposes only channel and opaque message. `connection.rs:219–234` cannot distinguish requests from replies without application decoding. | Specify that transport admission uses the larger limit. Existing request-specific checks remain downstream. |
| Low | `network.md:140`, T6 | The failure table says malformed consensus frames block their sender universally. T6 explicitly exempts backfill and sync. Oversized frames also need clear precedence. | `network.md:96` distinguishes blocking from resolver drops. N1 drops oversized payloads before application decoding. | Split the row by T6 behaviour and state that transport size rejection precedes application malformed-message handling. |
| Low | `0057:45`, `network.md:57,149` | The excluded in-flight frame is described as at most `MAX_MESSAGE`, which is only its application payload bound. | CW `authenticated/lookup/network.rs:72–76` adds framing overhead. `authenticated/data.rs:44–50` permits 16 additional bytes before encryption overhead. | Say “application payload per receiving connection” and label the memory figures as estimates excluding framing, encryption and allocation overhead. |

## Missing tests

- **Pre-queue rejection:** With the consumer stopped, send an oversized payload into an otherwise empty mailbox, then fill every slot with valid payloads and verify all survive. This distinguishes rejection before enqueue from filtering on dequeue.
- **Inbound-only enforcement:** Send an oversized-for-channel payload to a receiver registered without a channel limit and verify actual delivery. A no-panic assertion alone permits silent sender-side rejection.
- **Rate accounting:** Use deterministic time and a burst of one to prove the oversized arrival consumes admission and the immediately following valid arrival waits until replenishment.
- **Two-limit channels:** Exercise request-limit-plus-one and reply-limit-plus-one separately, proving the intended enforcement layer.
- **Network maximum:** Exercise the exact network maximum and preserve the upstream over-maximum failure behaviour independently of N1.

## Anything to simplify

- Define the transport payload limit once in network Definitions and reference it from C1, C2 and N1.
- Keep the existing frame-count mailboxes and one inbound length comparison. Additional byte counters or shared budgets are unnecessary.
- Keep the excluded-memory inventory in Decision 0057 and reference it from C2.

**Verification scope:** The pinned source and existing Kestrel size vectors support the arithmetic and proposed enforcement point. Patch 8 is unwritten, so its implementation, failing-first test results, actual memory consumption and Linux/Windows behaviour remain **unverified**. No changed rule introduces persistent writes or alters signing, quorum, finalization, signatures or deterministic execution.