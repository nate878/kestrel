**Verdict — Reject.** The sizes record closes the prior QMDB error-classification findings on sound storage. G4 can still accept a journal that lost committed history.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [recover.rs:311](/home/nate/kestrel-wt/pr8a/crates/execution/src/store/recover.rs:311) | Losing the oldest sizes blob can be treated as ordinary pruning. | CW’s `journal/contiguous/fixed.rs:1083–1104` derives the start from the oldest surviving blob for an aligned checkpoint. G4 checks only the tip entry. `holds_request` then silently excludes the lost heights. | Persist the sizes record’s genesis or handover origin. In G4, require coverage from `max(origin, durable floor)` through the tip, allowing the existing one-entry repair. |
| Medium | [store/serve.rs:150](/home/nate/kestrel-wt/pr8a/crates/execution/src/store/serve.rs:150) | Backfill can serve below the durable floor after an interrupted prune. | The floor is synced before CW removes sections. `backfill_block` returns `Some` before consulting the floor, and G4 accepts the surviving older sections. | Check the floor before reading. Keep a missing entry within the allowed range as corruption. |
| Medium | [sync/mod.rs:82](/home/nate/kestrel-wt/pr8a/crates/node/src/sync/mod.rs:82) | Aborting `Sync.handle` leaves the resolver running. | The handle belongs to a sibling watcher. Aborting it skips route cleanup and dropping CW’s resolver handle leaves its task alive. The sim’s member-wide abort covers both. | Tie resolver cancellation and route cleanup to the returned handle. |

CW’s MMR range proofs and Boundary pins use the retained frontier peaks and nodes above it. The lock excludes pruning during a serve, and each request rechecks coverage. G2 records only durable commit boundaries, handover starts at X, and ordinary crash cuts leave G4 the right tip entry or one to append. A missing archive tip yields `Stop::Corrupt`. Marshal’s height lookup can safely follow lock release.

CW polls completed serves before receiving more input, and permits bound storage tasks. Wire bounds hold with 14 bytes of response overhead. QMDB proof scratch and decoded data are additional to the frame bound. The operation buffer cap drops to 8,708. Subscriber-scoped verdicts preserve replacements, full routes return `Unresolved`, and duplicate requests are refused synchronously.

`reopen` retries only exclusivity errors and still fails on persistent ownership. B3 separately checks durability at vote release. The cause of the transient open in that run and test execution are **unverified**.

**Missing tests**

- Lose an oldest sizes blob, and separately interrupt a prune after floor sync.
- Serve arbitrary retained Boundary starts after handover, prune between requests, and verify local read failures stop the engine.
- Exercise saturation, cancellation, replacement, and shutdown through the live resolver.
- Round-trip the Boundary key and require the offer fixture to match the requested height. `engine_serves_sync` covers the missing-finalization path.

`blocks_reply_cut_to_fit` and the producer-level `no_store_no_reply` checks cover their stated cases.