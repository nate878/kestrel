# M1 PR 8c: Codex findings and rulings

Budget: 1 round (tests and simulation), now used. Round 1 verdict: **approve with fixes**, with 5 Mediums. All five are fixed below; nothing was re-reviewed.

| # | Finding | Ruling |
|---|---|---|
| 1 | `m1_flooded_peer` can pass vacuously. Its sampler misses short peaks, `served > 0` counts the honest request, the vote block cuts the flooder, and the honest reply may arrive after the flood. | **Fixed.** The sampler is deleted, because `Permit::take` bounds serves by construction and `serve_tests` proves D-2. The flooder now counts its own answered State and Blocks requests by request ID (28 and 47). The honest request is made as the flood starts and must be served while the flood still runs; its earlier 10 s delay was `REQUEST_TIMEOUT` on the silent member 3. Malformed votes go only in the flood's second half, because a block cuts every channel. Only one sync frame in eight is now limit-size, which keeps the flood within its 50 Mbps uplink. |
| 2 | `max_reply` can pass without exercising `OVER`. | **Fixed.** Each fake is counted separately, and both must answer. |
| 3 | The Task 6 restart bars are incomplete. | **Fixed:** the kill comes only after the member has fetched state (`fetched > 0`); the member commits past X before the second kill; the second restart is served no sync request (the serve metric is unchanged, and was above 0 before). The member's finalization is read from its own marshal. The member's own vote is not checked, because finalizing through its own marshal already shows it is live. |
| 4 | The timeout and refetch assertions are weak. | **Fixed:** the stop must fall within `[SYNC_LIMIT, SYNC_LIMIT + 5 s)`, and the sampled refetch must be above 0. `range_again` is still taken from a fresh offer by member 0 just before the restart, not from the offer the member accepted. The sim does not expose that offer, and both are offers at the tip. |
| 5 | The pruned-floor tests used an explicit `b`, and residual 1 was unproved. | **Fixed:** `b` is computed by R3 (`retention`) at tip `X` and equals the peer's archive floor. In the residual-1 test, the old-X handover begins and syncs its state before the peer prunes; the blocks it then needs are no longer served, and a handover to the newer X succeeds. |

Missing tests Codex listed:
- **A kind-1 entry rewritten in the sim:** this stays a store-level test (`wal_entry_kinds_decode_strictly`). Reported to the owner.
- **`b = 0`, `s = 0`, and the `recent` verdicts in `young_chain`:** deferred (minor).
