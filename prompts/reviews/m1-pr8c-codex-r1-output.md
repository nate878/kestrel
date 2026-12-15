**Verdict: approve with fixes.**

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `sim/src/scenarios/m1_clients.rs:213,241,306–337` | Flood coverage can pass vacuously. | The 10 ms sampler misses short peaks. Commonware’s resolver aggregates successful serves across peers, so the honest request alone satisfies `served > 0`. The malformed vote can disconnect the sync flooder, and the honest reply can arrive after the flood. | Record peak occupancy at permit acquisition. Pace requests to the quota, assert replies by flooder request ID for both kinds, and require the honest reply during active flooding. |
| Medium | `sim/src/scenarios/m1_state_sync.rs:292–342` | Oversized reply coverage can pass without exercising `OVER`. | Two sends from `EXACT` satisfy the shared counter. Fakes answer every key. Commonware matches responses by peer and request ID before consumer validation. | Count each fake separately for matched `State` requests and observe the oversized frame at the channel-size filter. |
| Medium | `sim/src/scenarios/m1_state_sync.rs:58–64,106–123` | Task 6 and AP6 pass bars are incomplete. | A 100 ms cutoff establishes only that startup is pending. Tip recovery allows a fresh sync. A finalization report can come from peers without the member voting or committing. | Gate the kill on observed sync progress, verify marshal installed X before the second kill, restart with sync replies withheld, and require the member’s finalize vote and committed header. |
| Medium | `sim/src/scenarios/m1_state_sync.rs:196–242` | Timeout and refetch assertions are weak. | The timer check has only a lower bound. Zero sampled operations passes, and `range_again` comes from a different offer sample. | Bound elapsed time around `SYNC_LIMIT`. Count completed operation replies against the accepted offer’s range and assert full refetch for this fixture. |
| Medium | `crates/execution/src/store/pruned_floor_tests.rs:57–95` | Exact-floor handover works with explicit `b = 8`; residual 1 remains unproved. | The usual retention calculation gives 11 at tip 15. The second test checks post-prune absence and starts directly at newer X. | Use tip 12 for a computed `b = 8`. Start the old-X attempt before pruning and observe it pending before retrying. |

Generation isolation and the live B3 probe check out. Raw-prefix probes run in generation-zero scenarios. The spliced-offer scenario requires a block and successful continuation. Commonware’s journal durability explains the full refetch. The reported 18,257 count is **unverified** independently.

**Missing tests**

- Rewrite a completed kind-1 entry with another block’s finalization and assert startup halts.
- Assert `b = 0`, `s = 0`, and post-sync `recent` verdicts in the young-chain scenario.