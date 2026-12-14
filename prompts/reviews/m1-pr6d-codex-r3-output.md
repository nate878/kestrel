**Verdict: Reject.** A crash during catch-up can leave valid node data that the engine refuses to reopen.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `engine.rs:217–228`, AP6 | Restart can require pruned genesis. | Commonware can commit a run of ancestors using only a descendant’s finalization (`actor.rs:2144–2147`). If both stores prune genesis and the node crashes before committing that descendant, `at_committed` is empty even though marshal has durable progress. `genesis_block` then returns `Stop::Corrupt`. | Add a Commonware resume path that uses the durable stream position in this case. Keep Simplex’s existing floor. |
| Medium | `actor.rs:1435–1464`, B4 / RT3 | Restart can erase blocks peers still need within the hour. | With durable processed height P and committed floor P+2, `derive_cutoff` only considers P+1 as a successor. Installing P+2 calls `prune_after_floor(P+1)`, which can delete whole recent sections well above b. | Clamp archive pruning on this restart path to b. |
| Medium | `archives.rs:166–177`, D-4 | Finalized archive files and disk lack a bound when delivery stalls. | Pruning follows committed height. Commonware keeps archiving later finalizations while an earlier gap blocks delivery (`actor.rs:811–854`, `1921–1947`). Section sizing bounds only the retained history behind a progressing tip. | Bound the backlog above committed height and hand off to state sync when the bound is reached. |

Commonware’s prunable archives implement both marshal traits directly (`store.rs:343,398`). Periodic pruning at b preserves pending deliveries. A floor at or below the processed height normally short-circuits through the restored cutoff, even if its block was pruned. If the cutoff does not cover it, `apply_floor` can update round state without advancing delivery height. Above that height, a covered durable successor dispatches normally. An installed floor dispatches from the anchor. Under finality safety, the selected height at or below the store tip names a committed ancestor, and G5 accepts replay within the four-ack window. An ordinary unacknowledged anchor is local. A first Y5 start may wait on peers for X.

C2 and `Limits::queued` agree with Commonware’s channel capacity formula: `10 × 23 × 1,364,224 = 313,771,520 B`, below 320 MiB. The panic tests cover deterministic engine-tree unwind and nested Tokio unwind. Test execution is unverified in this read-only review.

**Missing tests**

- Restart after pruning genesis while the only archived certificate is above the committed tip.
- Lose two to four acknowledgements across a section boundary and verify peer backfill still works.
- Hold a delivery gap while later certificates arrive and verify the archive bound.
- Exercise PR 8’s first synced start with X absent locally.