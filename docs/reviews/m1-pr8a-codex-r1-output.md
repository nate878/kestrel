**Verdict — Reject, round 1.** State serving suppresses local storage failures, and a cancellation race can strand a replacement request.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [serve.rs:216](/home/nate/kestrel-wt/pr8a/crates/node/src/sync/serve.rs:216) | State serving hides corruption. | `Err(_)` drops every QMDB error. Pinned `qmdb/sync/source.rs:558–583` propagates journal and proof read failures. `qmdb/mod.rs:299–306` can return `DataCorrupted`. | Allowlist the verified range, prune and non-commit errors. Send remaining errors through the halt receiver. |
| Medium | [fetch.rs:132](/home/nate/kestrel-wt/pr8a/crates/node/src/sync/fetch.rs:132) | Cancellation can retire a replacement request. | `Drop` removes the route before enqueueing key-wide `retain`. A replacement can enqueue first. CW `engine.rs:238–245` then cancels it. A stale `Ignored` also retires the entire key (`:547–553`). | Use CW subscriber identities per request, retain by identity, and drop obsolete verdict senders. |
| Medium | [fetch.rs:108](/home/nate/kestrel-wt/pr8a/crates/node/src/sync/fetch.rs:108) | Resolver shutdown leaves waiters pending. | CW returns `Feedback::Closed`. The waiting map still owns the reply sender, so `next()` stays pending. | Handle closed submissions and close existing routes when the resolver exits. |
| Medium | [serve.rs:234](/home/nate/kestrel-wt/pr8a/crates/node/src/sync/serve.rs:234) | Backfill treats a missing required block as the end of a reply. | R3 requires every height from the archive floor through the published tip. `Offer` stops with `Stop::Corrupt` for a missing tip. `Blocks` silently truncates, including at the tip. | Check missing heights against the durable archive floor and published tip. |
| Low | [serve.rs:230](/home/nate/kestrel-wt/pr8a/crates/node/src/sync/serve.rs:230), D-3 | The frame limit holds, but peak backfill allocation can exceed one reply. The compile-time state bound is absent. | Backfill holds decoded blocks while encoding a second copy. The batch fit and maximality checks are test-only. | Encode incrementally with bounded block scratch and add the compile-time bound. |

The pinned wire allows 14 bytes of response overhead. The 129-operation bound is 1,041,061 bytes, 130 exceeds `VALUE_MAX`, and requests fit the 1 KiB cap. Y1’s window stays at 8,192 operations and its buffered cap falls to 8,708. The pins fence keeps peer locations in range. CW drains ready serve completions before receiving another frame, and the producer’s RAII permit caps spawned reads. The offer snapshot is lock-consistent, and marshal’s later height lookup can return busy after pruning. The sim uses the existing wrappers and stops on the engine result.

**Missing tests**

- Inject serving read corruption and a missing retained height, and assert the engine stops.
- Exercise same-key replacement, resolver shutdown and retry through the real resolver.
- Round-trip a successful offer with the tip’s actual marshal finalization.

Current-head test execution is **unverified**.