# M1 PR 4a: Codex findings

Safety code: 3 rounds at most. Prompts: `m1-pr4a-codex-r1.md` and later rounds.

## Round 1

Prompt: `m1-pr4a-codex-r1.md`, at commit 41e38cc (its prompt committed on top). Reviewer: Codex CLI 0.172.0 (`codex exec -s read-only`, run locally; tests not run, read-only sandbox). Output, verbatim:

**Verdict: approve with fixes.**

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [cache.rs:64](/home/nate/kestrel-wt/pr4a/crates/node/src/pool/cache.rs:64), T4 | A clock rollback can leave an expired key visible. | `expire` stops at the FIFO head. `caches_bounded` explicitly expects a later-inserted key to remain visible at age 650 s. The cap and never-expire-early guarantee hold. | Index expiry by insertion timestamp and capacity eviction by insertion order. Remove expired keys from both indices. |
| Medium | [build.rs:53](/home/nate/kestrel-wt/pr4a/crates/execution/src/store/build.rs:53) | `Store::build` drains the iterator before ancestry, BV1, or BP3 checks. | A missing parent or BP3 empty block still consumes the entire iterator. An unbounded iterator can exhaust memory. `Order::new` collects the references again. The T5 caller is bounded. | Pass the iterator through, skip consumption on rejected and BP3 paths, and bound the single collection for the documented T5 input. |
| Low | [pool.rs:107](/home/nate/kestrel-wt/pr4a/crates/node/src/pool/pool.rs:107) | Arrival counter exhaustion corrupts indices. | Once the counter saturates, subsequent accepted inserts reuse `u64::MAX` and overwrite `by_arrival`. Equal `recent_ms` also overwrites `by_recent`. | Check the increment before mutation and refuse on exhaustion. |
| Low | [pool.rs:140](/home/nate/kestrel-wt/pr4a/crates/node/src/pool/pool.rs:140) | Timestamp saturation diverges from BV1 at the upper boundary. | BV1 rejects every child when `tip_ms + 50` overflows. The pool tests a hypothetical child at `u64::MAX` and can retain entries. | Use checked addition and expire all candidates when no child timestamp is representable. |

`Priority` is total and consistent with `Eq`. Its lengths are positive, the products fit `u128`, and BP2 preserves the base comparison and sender queues. Pool eviction is worst-first, newest on ties, and refusal precedes mutation. V3 advances every included sender’s nonce, so one nonce rule suffices. The normal window boundary matches V2 and decision 0039. The READMEs, T5 test line, and STATUS otherwise agree with the split.

Verified Commonware `2a4fd93` from package source. `Clock::current` uses wall time and `utils::cache::Cache` uses Clock2Q+ replacement. Test execution is **unverified** because Cargo could not create `target` on the read-only filesystem.

**Missing tests**

- Rollback with an expired key behind a live FIFO head, then insert at capacity.
- Mixed-size multi-eviction and a refusal after staging an eviction, checking all indices and bytes.
- Reinsert an evicted ID into the same pool after freeing space. Submit a same-ID copy with a different signature.
- Arrival exhaustion, `tip_ms + 50` overflow, and iterator non-consumption on rejected or BP3 builds.
### Responses

| # | Severity | Finding | Verified? | Action | Rules |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | After a clock rollback an expired key stays visible | **Yes.** T4 says "for at most 10 minutes". The FIFO stopped at a live head, and the test asserted the wrong behaviour. | Test first: `caches_bounded` now requires each entry to expire by its own time after a step back, and the oldest time to leave at the cap (red, then green). `Expiring` keeps one index ordered by (time, count) for both expiry and eviction, in place of the FIFO. | None. One structure replaces two. |
| 2 | Medium | `Store::build` drains the iterator before its checks | **Yes.** | Test first: a counting iterator is read zero times on `MissingAncestry` and past K (`builder_needs_a_held_parent`, `empty_past_k`; red, then green). `build` passes the iterator through, and `Order::new` collects it once, only after the parent, BV1's header items and BP3. No cap is added: T5 bounds the caller. | None. The intermediate copy is deleted. |
| 3 | Low | Arrival counter exhaustion | True in principle (2⁶⁴ inserts). | `insert` refuses before any change when the counter cannot advance. | None. |
| 4 | Low | `tip_ms + 50` saturates where BV1 has no child | Yes. | `committed` uses checked addition: with no child time, every transaction leaves. Tested at `u64::MAX − 10`. | None. |

Missing tests:
- **A rollback behind a live head, then an insert at the cap:** added (finding 1).
- **A mixed-size multi-eviction, and a refusal after an eviction was staged, with every index and byte total checked:** added to `pool_bounds_and_eviction`.
- **Reinserting a removed ID into the same pool, and a same-ID copy with other signature bytes:** added.
- **`tip_ms + 50` overflow, and iterator non-consumption:** added.
- **Arrival exhaustion:** not added. It needs 2⁶⁴ inserts, or a test-only setter for a private field. The check is one line.

## Round 2

Prompt: `m1-pr4a-codex-r2.md`, at commit 75512ac (its prompt committed on top). Output, verbatim:

**Verdict — approve with fixes.**

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [cache.rs:65](/home/nate/kestrel-wt/pr4a/crates/node/src/pool/cache.rs:65), T4 | Wall time cannot enforce a 10-minute elapsed lifetime. | Insert at wall time 1,000 s, then roll back 100 s. After 600 elapsed seconds, the key still appears 500 s old. A forward jump can expire it early. Sorting fixes expiry for each supplied timestamp. Pinned Commonware `Clock::current()` uses `SystemTime::now()`. | Pass monotonic elapsed time into the cache, with a deterministic source in simulation. |
| Low | [cache.rs:38](/home/nate/kestrel-wt/pr4a/crates/node/src/pool/cache.rs:38) | Rollback changes which entry is evicted at capacity. | `caches_bounded` now expects the second arrival to leave before the first. The approved plan’s `VecDeque` evicted in arrival order. The wrapping counter can also reverse equal-time arrival order. | Keep FIFO capacity eviction and timestamp-ordered expiry, or explicitly approve timestamp eviction and define the tie behavior at rollover. |
| Low | [order.rs:69](/home/nate/kestrel-wt/pr4a/crates/execution/src/ledger/order.rs:69) | The public builder accepts an unbounded iterator. | `collect()` drains it before the block limits apply. The intended T5 caller supplies at most 10,000 entries. | Enforce the documented candidate cap before collection. |

`build` leaves the iterator untouched on parent, height, epoch and BV1 refusals, and past K. Within K it consumes the source in one pass. Execution, root staging and certification follow that pass, so a late storage failure can occur after consumption. A reachable late inner `Reject` on valid M1 state is **unverified**.

The cache cap and index consistency hold. The pool’s checked arrival increment and `tip_ms + 50` overflow handling are correct. BP2 ordering is preserved.

Verified Commonware runtime and cache source at `2a4fd93`. Test execution is **unverified** because Cargo could not create its target directory on the read-only filesystem.
### Responses

| # | Severity | Finding | Verified? | Action |
| --- | --- | --- | --- | --- |
| 1 | Medium | Wall time cannot enforce 10 elapsed minutes | True: a step back makes an entry look younger, and a jump forward expires it early. But the pinned runtime's only clock is `Clock::current()` (`SystemTime`), which every Kestrel timer uses (BV2, AP4, proof serving's deadline), and AP4 already pauses the node on a clock jump. An entry kept past 10 minutes stays within the 100,000-entry cap, so memory stays bounded. An entry expired early costs one repeat signature check under T3's budget. | **No change, for the owner.** A monotonic source would be a new mechanism, and CW has none (process rules 1 and 2). T4's time is the runtime clock's, like every other Kestrel timer. |
| 2 | Low | At the cap, a rollback changes which entry leaves | Yes: the oldest time leaves, which is T4's "evict the oldest". The plan's `VecDeque` was replaced in round 1 to fix expiry, and one index now serves both. The counter's wrap needs 2⁶⁴ inserts. | No change. Recorded as built in the plan. |
| 3 | Low | `build` accepts an unbounded iterator | As in round 1: T5 bounds the only caller. | No change. A second cap would duplicate T5's rule (process rule 2). |

Round 2 changes no behaviour and finds no High, so there is no round 3 (the owner's process rules). Finding 1 is left to the owner.
