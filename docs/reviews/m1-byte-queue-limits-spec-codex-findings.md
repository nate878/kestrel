# Byte-based queue limits (network C2, decision 0057): review findings and dispositions

Spec only. Round budget: 2 (specs); 1 used. Codex round 1 (verbatim in `m1-byte-queue-limits-spec-codex-r1-output.md`): **approve with fixes**, no High. It recalculated the bound and found the recommendation to defer reasonable. Every fix is wording or test precision, so no second round was run.

| # | Severity | Finding | Disposition |
| --- | --- | --- | --- |
| 1 | Medium | N1 promised more than Commonware does (the connection survives, sending never panics). | **Fixed.** N1 covers received payloads over the channel's limit and within `MAX_MESSAGE`; everything else is named as shipped. |
| 2 | Medium | The transport test could wait forever, and its count alone proves no delivery. | **Fixed.** One deadline, one connection, marked frames, an exact count. |
| 3 | Medium | A channel with a request and a reply limit had no stated check before queueing. | **Fixed** in the Definitions: the larger limit before queueing, the request's own after. |
| 4 | Low | The failure table blocked the sender on every consensus channel, against T6. | **Fixed.** |
| 5 | Low | The frame being received was sized without framing. | **Fixed.** Payload only, the figures approximate. |

Missing tests: filling every slot after an oversized frame, the inbound-only case and the rate case are in the named tests. A request over its own limit is storage P2's (dropped when taken). `MAX_MESSAGE` itself is covered by Commonware's own suite, which F2 runs.

**Afterwards (owner, 2026-12-22):** the proposal was declined (decision 0057), so the spec changes these findings improved were dropped from the pull request. Findings 1 to 3 apply if the patch is ever taken up, finding 4 is open again as a STATUS follow-up, and finding 5's wording is kept in 0057.

Before Codex, the `reviewer` agent ran once: no High, 3 Mediums and 6 Lows, all fixed in the commit after the first.
