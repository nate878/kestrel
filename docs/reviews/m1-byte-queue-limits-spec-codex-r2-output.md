## 1. Verdict: Approve with fixes

The owner’s decision to defer the patch preserves C2 and every hard rule. The diff changes documentation only. No production code, normative specification, or test changes remain.

Verified against Commonware `2a4fd93`. Both queue-bound calculations are correct, including the ingress network’s fifth slot for the node itself.

## 2. Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | `docs/decisions/0057-byte-bound-on-queued-input.md:14` | “Cannot bound bytes” contradicts the existing C2 bound. | Commonware’s `channels.rs:216–226` enforces finite capacity. The network message limit supplies a finite byte bound for every mailbox and their sum. | Say it cannot enforce an independent byte budget or a smaller per-channel frame limit before enqueueing without a patch. |
| Low | `0057-byte-bound-on-queued-input.md:26` | The claimed savings condition is too restrictive. | A reader consuming more slowly than arrivals can accumulate oversized frames without stalling completely. Even one oversized queued vote consumes more payload space than the proposed limit permits. | Say the **maximum** saving occurs when queues are full of maximum-size frames. |
| Low | `docs/research/cw-channel-frame-limit-issue.md:11` | The assertion about upstream `main` at `e8a221123` is **unverified**. | The pinned source confirms the described behavior. Neither available local Commonware checkout resolves that upstream revision, and the remote commit could not be retrieved. | Verify the revision before filing or retain only the verified release statement. |

The ingress peer-count discrepancy and malformed-frame failure-table conflict are pre-existing and correctly recorded in STATUS. Neither requires reopening Decision 0057.

The declined bound recalculates to **70,614,722 bytes**, saving **141,990,206 bytes** of queued application payload. The decision correctly excludes framing, allocation overhead, in-flight input and downstream retention.

No changed crash, malformed-input, timeout, corruption, signing, or platform-specific execution paths exist. The historical upstream duplicate search remains **unverified**.

## 3. Missing tests

- None required for this documentation-only change. Existing `queues_within_c2` and `message_limits_cover_every_kind` cover the retained bound. Test execution was **unverified**.
- If the proposal returns, retain the round-one transport cases for oversized rejection, subsequent full mailbox capacity, rate charging and exact boundary acceptance.

## 4. Anything to simplify

- Rename Decision 0057 to “No tighter byte bound on queued network input for now” to avoid implying that queued input currently has no byte bound.
- Keep the upstream issue focused on the verified pinned release if the `main` comparison cannot be reproduced.