# Codex findings: S4 PR 4c, the sync handover

## Round 1

Reviewer: Codex CLI, read-only, on `s4/sync-activate` at the prompt commit after `c94ca1a`. Prompt: `s4-pr4c-handover-codex.md`. The review, verbatim:

> **Verdict: Request changes.** `git diff --check` passed. Review was static in the read-only sandbox.
>
> | Severity | File or rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | High | `handover.rs:137–147, 213–221` | `finish` can publish an ID for a directory whose state was never synced. | It accepts an independent `Layout` and `State`, then checks only the state root. State synced under another prefix can pass, leaving the destination stamped before G4 fails. `begin` then refuses retries. | Bind state sync and handover to one destination and validate that binding before writes. |
> | Medium | `handover.rs:181–196`, `disk.rs:147–175, 250–252` | Empty WAL sections can survive retries and accumulate across targets. | CW durably creates the section before writing the frame. After a crash, an empty section yields no frame, so `Wal::is_empty` skips cleanup. Recovery opens every section, and the replay cap counts only selected frames. | Remove the no-ID WAL partition before opening a fresh WAL. |
> | Medium | `handover.rs:86, 152–168` | The retention span has no enforced bound. | `finish` loads `X.height - b` digests before validating pin count. CW rebuilds the archive index from every retained record on open. The reuse predicate itself uses an indexed gap lookup. | Enforce the supported retention span at `begin`, check pins before archive reads, and feed history in bounded chunks. |
> | Low | `handover_tests.rs:25–26, 161–167` | The test skips the commit that should prune X’s WAL section. | The fixture ends at X+2, but the assertion needs X+3’s header and breaks before committing X+2. | Extend the fixture and assert that X’s WAL section is gone. |
>
> At `2a4fd93`, CW syncs the operation journal and persists the frontier and grafted metadata before returning. The extra state sync is redundant. G4 guards both re-application and replay, and G5 acknowledges X by digest. Refused backfill writes nothing. Wrong-count pins leave history untouched, while wrong-root pins write and discard scratch history as specified by Y2. Neither installs peer data.
>
> **Missing tests**
>
> - Fault-inject inside floor/archive reset, cross-section backfill sync, history reset/append, WAL replacement, and boundary/ID writes.
> - Retry across a changed target and floor after an interrupted replacement.
> - Reject matching-root state from a different destination before publishing the ID.
> - Redeliver X through G5, then commit through X+2 and reopen.
> - Restart after refusing a response with a valid prefix and invalid tail, then verify no prefix was persisted.

### Responses

All findings were checked against the code and fixed test-first. Spec `4b8c9d1`, red `8d89b51`.

- **High, `finish` can stamp a directory whose state is elsewhere: confirmed, fixed.**
  - **Reproduced:** with a state synced under another prefix at X's root, `finish` wrote the ID, then G4 halted with "synced boundary entry is never re-applied". `begin` then refused every retry, so the directory had to be wiped.
  - **Fix:** `State` now keeps the prefix it was opened or synced under. Before anything is written, `finish` refuses a layout whose prefix is not the handover's, and a state whose prefix is not the handover's (`Error::Handover`).
  - **Test:** `handover_refuses_a_state_from_elsewhere` covers both cases. Each leaves the directory unopenable, and an honest handover then completes.
  - **Why not have the handover run the state sync itself:** that would put the state sync's peer and retry handling, and the generic parameters, into `Handover`. Checking the prefix closes the same hole with less code.
- **Medium, empty WAL sections survive: confirmed, fixed.**
  - **Reproduced:** an empty section blob at X + 5 survived the handover.
  - **Fix:** `finish` now always destroys the WAL partition before appending X's entry, whether or not it holds a frame.
  - **Test:** `handover_replaces_the_whole_wal`. The WAL then holds only X's section.
- **Medium, no bound on the retention span: fixed by streaming, without a new limit.**
  - RT1's window is 7 days plus 1 hour, about 2.4 million heights at 250 ms, and no constant in blocks exists. A cap would be a new Limits row needing the owner, so the work is bounded instead.
  - `History::sync_from` checks the pins' count before the archive is read.
  - The digests are streamed from the archive in chunks of at most `APPEND_CHUNK` (4,096) through `HistorySync::append`, so memory no longer grows with X.height − b.
  - `History::sync` itself now runs on the same streamed path.
  - **Test:** `history_sync_in_chunks_takes_exactly_the_suffix`. Appending past the suffix is the node's `SyncDigests`, never a wrong root blamed on the peer.
  - CW's archive index over the held run is the same one every node keeps for its window.
- **Low, the fixture never commits X + 2: confirmed, fixed.**
  - The chain now reaches X + 3, so `assert_handed_over` commits X + 1 and X + 2 and reopens after each.
  - It then asserts that X's synced WAL section was pruned: the oldest section is X + 1.
- **Missing tests:**
  - **Faults inside steps:** `handover_torn_writes_restart` makes every sync fail, keeping a random prefix of unsynced writes, at seven points:
    1. while resetting an earlier attempt's archive and floor;
    2. inside the second backfill response, which crosses an archive section;
    3. inside the history sync;
    4. inside the leaf append;
    5. inside the WAL replacement;
    6. inside the boundary record;
    7. inside the ID write.
    Each failure is a storage error, never corruption. Each restart refuses to open, then completes the handover. These passed on the first run.
  - **Retry across a changed target and floor after an interrupted replacement:** covered by `handover_restarts_with_another_x` (X + 1 stopped after its WAL entry, then X; a lower b; a hole) and by the torn `Begin` case.
  - **A state from a different destination:** `handover_refuses_a_state_from_elsewhere`.
  - **X redelivered through G5, then commits through X + 2:** in `assert_handed_over`.
  - **A response with a valid prefix and a bad tail:** in `handover_drops_bad_peers_and_goes_on`. It is refused whole, and a handover begun again still wants X.
- **Durability:** Codex confirmed that CW syncs the operation journal and its metadata before returning, so no explicit sync was added.

## Round 2

Reviewer: Codex CLI, read-only, on `s4/sync-activate` at `5e86d4f`, in diff mode over `c94ca1a..HEAD`. The review, verbatim:

> **Verdict: Request changes.** Static review against CW v2026.11.0. `git diff --check` passed. I did not run the tests in the read-only sandbox.
>
> | Severity | File or rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | High | `handover.rs:150–159,229`, Y5.1 | `finish` can still stamp a directory whose state is elsewhere. | Two CW storage contexts can point to different directories and both use prefix `node`. State synced in A passes the prefix and root checks for a handover in B. B gets the ID before G4 discovers the missing state. The new test varies only the prefix. | Bind state sync and handover to the same storage session. Add a regression with identical prefixes in separate directories. |
> | Medium | `handover.rs:199–202`, Y5.4 | WAL replacement still depends on recovering the WAL it intends to discard. | `Wal::init` opens every section and decodes every frame before `destroy`. A malformed complete frame blocks every retry, and the replay cap does not cover frames below `u64::MAX`. Empty sections are removed if recovery succeeds. | Remove the no-ID WAL partition directly, treating an absent partition as success, then open a fresh WAL. |
> | Medium | `handover.rs:83–95` | The retention span still has no enforced operational bound. | Both callers cap the digest buffer at 4,096. CW’s archive index still grows per retained block, its history journal keeps per-segment state, and `begin` accepts any span up to X. The round-1 response resolves the digest allocation only. | Enforce a supported span before opening the archive, or document and enforce that bound at the caller. |
> | Low | `history/sync.rs:154–182` | `HistorySync::append` does not enforce its advertised batch bound. | A slice larger than 4,096 is accepted if it fits the remaining suffix, and all of it enters one MMR batch. Both current callers respect `room()`. | Enforce `room()` inside `append`. |
>
> `finish` checks the pin count before its first archive read. By inspection, `History::sync` still consumes the exact suffix, fuses the iterator, probes at most one extra digest, and preserves the local-versus-peer error classes. I found no new panic in those paths. The extended fixture now redelivers X, commits through X+2, and checks that X’s WAL section was pruned.

### Responses

Red `3593055`, then the spec and the fix.

- **High, checking the prefix is not a binding: confirmed, fixed by binding.**
  - Two CW storage roots can share a prefix, so round 1's check (the state's prefix against the handover's) could not tell them apart.
  - **Fix:** this is round 1's suggestion, which I first declined.
    - `Handover` now keeps the layout from `begin`, and runs the state sync itself: `sync_state(peers)` calls Y1 to X's `state_root` with the handover's own storage context and layout.
    - `finish(pins)` takes no state or layout, so a state from any other directory cannot reach it.
    - Finishing before the state is synced is `Error::Handover("the state is not synced")`, before any write.
    - `State` no longer keeps a prefix.
  - **Tests:**
    - `handover_refuses_steps_out_of_order` covers:
      - finishing unsynced;
      - finishing before the backfill;
      - a state peer at another height, which is dropped (`RootNotInHeader`) and leaves the handover unsynced;
      - the directory not opening.
    - `handover_drops_bad_peers_and_goes_on` syncs the state twice: the first state is closed before the second sync, and leaving it open fails with `BlobAlreadyOpen`.
    - A red test for two roots sharing a prefix cannot be written: the deterministic runtime has one storage root per runner, and after the fix the misuse does not compile.
- **Medium, the WAL is decoded before it is replaced: confirmed, fixed.**
  - **Reproduced:** a complete frame of unknown kind, left by an earlier attempt, made `finish` fail with `Corrupt`, on every retry.
  - **Fix:** `Wal::remove` removes the `{prefix}-wal` partition unread through CW's `Storage::remove(partition, None)`, treating `PartitionMissing` as already removed, as CW's own journal `destroy` does.
  - Nothing in a no-ID directory's WAL was ever committed, and the handover never reads it, so this treats no corruption as data. G4 still decodes every frame strictly once the ID exists.
  - **Test:** `handover_replaces_the_whole_wal` now adds an undecodable frame beside the empty section.
- **Medium, no enforced bound on the span: answered, no change.**
  - b is not a peer's input. The runtime supplies it from its retention rule (R3, "The node runtime supplies b from its retention rule"), the same b that R3's pruning uses.
  - The archive index and the history over b … X are therefore what R3 keeps on every node in steady state, and the handover adds nothing beyond that window.
  - Y5's introduction now says so.
  - A cap on X.height − b in blocks would be a new limit, which is for the owner to decide; it is flagged in STATUS.
- **Low, `append` does not bound its MMR batch: fixed.**
  - `HistorySync::append` now applies any slice in MMR batches of at most `APPEND_CHUNK` (4,096). `room()` is how many digests the caller should read before the next append.
  - **Test:** `history_sync_long_slice_is_applied_whole` appends 4,100 digests in one slice and checks the root. The batch size itself cannot be observed.
- **Mutation checks:** each new guard turns a test red when removed: the state closed before a second sync, the state closed before G4 opens, the WAL removal, and the missing-partition case.

## Round 3

Reviewer: Codex CLI, read-only, on `s4/sync-activate` at `c601771`, in diff mode over `5e86d4f..HEAD`. The review, verbatim:

> **Verdict: approve with fixes.** Two documentation fixes. Static review against CW v2026.11.0. `git diff --check` passed. Tests were reviewed but not run in the read-only sandbox.
>
> | Severity | File or spec rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | Low | Y5.5, `docs/spec/storage.md:281` | The spec promises a second state-root check. | `finish` takes the root from its owned state at `handover.rs:182`. Y1 verifies the offer against X and checks the rebuilt root before returning the state. | Say that step 5 records the canonical root verified by Y1. |
> | Low | Failure handling, `docs/spec/storage.md:310` | The WAL corruption rule is broader than Y5.4. | The failure table says an unknown entry kind halts the node. Y5 deliberately discards the unfinished handover’s WAL unread, and the new test covers an unknown kind. | Scope the row to WAL entries read by G4 and point to Y5.4 for unfinished handovers. |
>
> With exclusive ownership of the directory, `finish` can stamp only the state synced by that handover. The stored context and layout also bind the archive, history, WAL and boundary. The state handle is dropped before a second sync and before G4 opens. Peer rejections and local errors retain their existing paths.
>
> CW durably unlinks the partition on success. `PartitionMissing` matches CW’s own journal `destroy` handling, and old handles refer to unlinked blobs independently of the replacement. Discarding the unfinished WAL is consistent with halting on corruption reported by G4.
>
> R3 is an acceptable caller contract for this PR. The runtime must derive `b` from retention when it wires up the handover. Total work and storage still scale with the retained span, while each MMR batch is capped at 4,096. A separate block-count ceiling would require an owner decision.

### Responses

Both are spec wording; no code changed.

- **Low, Y5.5 promised a second root check: fixed.** Step 5 now records the canonical root of the state the handover synced, which Y1 verified against the offer and the rebuilt database before returning it. Round 2 dropped the second check from `finish`, since Y1 guarantees it.
- **Low, the WAL failure row was broader than Y5.4: fixed.** The row now covers WAL entries G4 reads once the configuration ID exists. It adds that an unfinished handover's WAL, in a directory without the ID, is removed unread (Y5 step 4).
- **The span:** Codex accepts R3 as the caller contract for this PR. The runtime must derive b from retention when it wires up the handover (PR 4d). A block-count ceiling stays an owner decision.

## Round 4: the handover's memory bound

Reviewer: Codex CLI, read-only, on `s4/sync-activate` at `050e4f0`, in diff mode over `28b41dc..HEAD`. This round reviewed the owner's memory-bound request: Y5 step 8, `SPAN_MAX`, and the measurement. The review, verbatim:

> **Verdict: request changes.** The cap is appropriate and the inclusive check is correct, overflow-safe, and returns `Error::Handover` before storage access. The documented peak still needs a bound that covers production inputs and retries.
>
> | Severity | File or rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | High | Y5.8 | The peak can exceed the stated bound. | At 3,145,729 inserts, CW holds both key tables during rehash. Together with translated keys and positions, that is at least 192 MiB. For a span 256 blocks above the resize threshold, 255 pending blocks with 403 receipts each and ordinary power-of-two `Vec` capacity of 512 add 16.44 MiB, exceeding the allowance before section overhead. CW’s documented 32–48 B already includes positions. | Budget rehash overlap, response allocation capacity, and per-section costs. |
> | Medium | `store/handover.rs:119`, Y5.8 | A retry can allocate against a previous span. | `Archive::init` rebuilds the old index before `held_run` rejects it. `History::sync_from` can also open old history before discarding it. History keeps per-blob state that grows with the span, including on G4 reopen. | Check or discard stale storage before opening it, or explicitly budget the previous attempt. Include history blob overhead and scope the QMDB exclusion through G4. |
> | Medium | `store/handover_memory_tests.rs:29` | The two samples do not establish the claimed peak. | Both use empty receipts and aligned fresh runs. Table load varies discontinuously, and two whole-run peaks can come from different phases, hiding temporary growth. | Add a resize-boundary case with full responses and a resumed run. Measure backfill, history build, and reopen separately. |
> | Low | `heap.rs:69` | Peak reset can lose a concurrent update. | Tokio workers and blocking threads share the allocator. The reset’s load/store can overwrite a higher peak. Realloc’s net delta correctly tracks live requested bytes, while a moving realloc can temporarily hold both allocations. | Synchronize reset and baseline capture. Describe the metric as requested heap. |
>
> Backfill and MMR batches stream. `held_through` queries CW’s interval map, and the handover writes one WAL entry and one boundary record. The allocator’s unsafe forwarding is sound. Nextest isolates the test and `TEST_SECTION` is test-only. F4’s roughly 5,200 archive files is reasonable at target cadence. The handover cap allows up to 8,194 archive files with section misalignment, plus history and QMDB. Tests were reviewed statically.

### Responses

All four were checked against CW's code and the measurements. The spec is `f58d375`; the code follows it.

- **High, the peak can exceed the stated bound: confirmed, fixed by budgeting.**
  - CW's `handles::Table` grows when an insert finds it three-quarters full, and holds its old and new slots during the rebuild (`commonware-utils` `handles.rs` `grow`, `rebuild`). That is up to 64 bytes per block for the index at that moment.
  - A full backfill response is 256 × (1,024 header bytes + 403 receipts × 132 bytes), about 13.6 MB, or about 17 MB with Vec slack.
  - My "32–48 plus 8" double-counted the position, as Codex said.
  - Step 8 now budgets:
    - the index at 64 bytes per block while the table doubles;
    - a cost per open file, two per archive section and one per 4,096 history nodes;
    - a full response;
    - the page caches.
  - The bound is now 64 MiB + 96 bytes per block, under 448 MiB at `SPAN_MAX`.
  - **Measured:** the 98,305-block run's last block doubles the table, and the full-responses run uses two 403-receipt responses. Its response phase peaks at 15.0 MB.
- **Medium, a retry allocates against the previous span: confirmed, budgeted.**
  - `BlockArchive::init` rebuilds an earlier attempt's index before `held_run` decides, and the history's `init_sync` opens the earlier MMR before it is destroyed.
  - Step 8 now counts the larger of this and an earlier attempt's span. Both are within `SPAN_MAX`, since `begin` refused anything larger.
  - The history's per-file state is in the per-block budget.
  - The exclusion of the state database's index (it grows with accounts, not the span) is now stated to hold through G4's open as well.
  - **Measured:**
    - "resumed" (a run stopped after its history, then begun again) peaks at 13.3 MB while opening its held index;
    - "retry, smaller" (a 32,768-block retry after a 98,305-block attempt) peaks at 8.4 MB.
- **Medium, two whole-run samples: fixed.**
  - The test now measures each phase: begin and the state sync, each backfill response, the history, the leaf, the WAL entry, the boundary record, the ID, and G4's open. The handover's test hook now runs at every step.
  - It has five runs:
    1. a span of 32,768 blocks;
    2. a span of 98,305 blocks, a table-doubling threshold;
    3. full responses;
    4. a resumed run;
    5. a smaller retry after a larger attempt.
  - Every phase's peak is checked against the bound for the larger span.
  - The regression check compares the same phase across runs: the history phase's growth per block must not exceed the index's growth plus 8 bytes. It is 55 against 54.
  - A finish that buffers every digest in an exactly sized Vec fails it (87 against 54).
- **Low, the peak reset races other threads: fixed.**
  - `reset_peak` now reads the live count again after storing, which recovers a peak recorded during the reset. Only an allocation made and freed within the reset itself can be missed.
  - The module documents the metric as requested heap bytes, not resident memory.
- **Confirmed by Codex, no change:** the cap's value, its inclusive check and error class; the streaming of backfill and history; the allocator's soundness; nextest isolation; `TEST_SECTION` being test-only; and F4's estimate.

## Round 5: the memory bound, again

Reviewer: Codex CLI, read-only, on `s4/sync-activate` at `d98abde`, in diff mode over `050e4f0..HEAD`. The review, verbatim:

> **Verdict: request changes.** G4’s QMDB rebuild can exceed the stated bound. Review was static against CW v2026.11.0.
>
> | Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | High | Y5.8, `store/recover.rs:112` | The state exclusion misses memory that scales with retained operations. | G4 rebuilds CW’s activity bitmap, grafted tree, and temporary graft inputs. A retained suffix of 2³⁰ operations needs 128 MiB for bitmap bits alone, even with a small handover span and few live accounts. Y1’s fetch window bounds outstanding operations, while these allocations depend on the retained log. | Explicitly exclude or separately budget all QMDB sync and reopen memory that scales with retained operations. |
> | Medium | `store/handover_memory_tests.rs:29–37,73`, Y5.8 test citation | The fixtures miss the combined backfill peak. | Insert 98,305 doubles the table, but it is a one-block response with empty receipts. The separate full-response run uses 249-byte headers and tightly sized receipt vectors. The spec also lists the wrong spans. | Correct the spans to 32,768 and 98,305. Add a batch whose first insert triggers growth, with maximum headers and production receipt capacity. |
> | Medium | `heap.rs:16–18,69–75`, `store/handover_memory_tests.rs:180–197` | A concurrent peak can be lost or charged to the next phase. | A Tokio allocation and free between reading the old peak and resetting it can disappear from both samples. A delayed `fetch_max` can land after reset. The hooks otherwise follow the expected phase order, including G4 after ID. | Capture and reset under the same nonallocating synchronization as allocator updates. |
> | Low | `store/handover_memory_tests.rs:113–119,259–269` | The history check catches a straightforward digest buffer, but supports a narrower claim than the spec makes. | Post-G4 live heap includes history and runtime allocations. Missing history samples silently become zero. | Require the history sample and compare peak above history-entry live bytes, with allowance for blob overhead. |
> | Low | `store/handover_memory_tests.rs:154–158,216` | Runs reuse directory names and ignore cleanup errors. | Fresh and retry cases share `(pid, x, b)`. A panic or failed removal can leave an ID that blocks a later run. | Use a unique RAII temp directory per case. |
>
> Backfill moves payloads through the acceptance vectors and encodes one block at a time. Archive section and history blob costs fit the revised storage allowance. G4 drops the original archive before rebuilding its presized index. A retry can hold the current index alongside older history, whose blob count is covered by the larger span.

### Responses

- **High, QMDB memory that grows with retained operations: confirmed, excluded explicitly.**
  - Step 8 bounds the handover's own heap, which is what the owner asked about: where up to 2.4 million blocks live.
  - The state database's memory is not the handover's. That covers its index, activity bitmap and grafted tree, which grow with accounts and retained operations, while syncing and when G4 opens it. Every node pays it at any height, with or without a handover.
  - Step 8 now says so. STATUS asks for it to be measured with the node's total resident memory at the testnet's expected account count, in PR 5 if the owner wants it in S4, otherwise in M1.
  - S4's pass bar in the design does not cover node memory, so no existing measurement is claimed.
- **Medium, the doubling fell on a one-block, empty response: confirmed, fixed.**
  - The large run is now 98,560 = 385 × 256 blocks. Its two oldest responses are as large as G1 allows: 1,024-byte headers and 403 receipts.
  - The last response's first block is the archive's 98,305th insert, which doubles CW's key table from 2¹⁷ slots while the full response is held.
  - The test asserts that this response is the run's largest peak, at least the old table's 1.5 MiB above the full response before it. Measured: 21.7 MB against 18.6 MB.
  - Receipt vectors are exactly sized, as CW's decoder sizes them from the encoded length.
  - The spec's spans are corrected, and the separate full-response run is folded into this one.
- **Medium, a concurrent peak can be lost or misattributed: fixed.**
  - `heap.rs` updates `LIVE` and `PEAK` under one spin lock, which never allocates.
  - `take_peak()` reads the peak and the live count and resets in one step, so every allocation counts in exactly one phase.
- **Low, the history check's claim: fixed.**
  - The hook records the live heap at each step. The history phase is measured above the heap held when it began, which is the live count at the last response's step.
  - Its growth per block between the fresh runs must be within 8 bytes, for history files. Measured: 1.
  - A missing sample fails the test.
  - The exactly sized digest buffer now fails it at 33 bytes per block.
- **Low, temporary directories: fixed.** Each case has its own directory, named by process and case and removed by a guard, even on a panic. Two leftovers from my earlier panicking runs were removed.

## Round 6

Reviewer: Codex CLI, read-only, on `s4/sync-activate` at `9305fe2`, in diff mode over `d98abde..HEAD`. The review, verbatim:

> **Verdict — approve with fixes.** The combined backfill fixture, atomic peak reset, and required history sample resolve their round‑5 findings. The temporary-directory fix is partial. The QMDB exclusion is appropriate for the owner’s retained-block question once the cap is stated consistently. Headers and receipts live in the disk archive, and history nodes live in the disk journal. `SPAN_MAX` gives that work a fixed 448 MiB requested-heap ceiling for accepted spans, independent of the time-based retention window.
>
> | Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | Medium | Y5.8, `docs/STATUS.md:438–439,504` | The 448 MiB figure still reads as an all-in cap. | CW v2026.11.0 allocates temporary graft inputs during state reconstruction. These scale with retained operations and can contribute to the handover peak. The execution README still excludes only Y1 buffers and the state index. | Label 448 MiB as the archive/history handover budget throughout. Explicitly exclude QMDB sync and reopen scratch space, and size the follow-up measurement by retained operations as well as accounts. |
> | Low | `heap.rs:19–38,46–78` | The lock adds crate-wide contention and contains checked arithmetic. | `System` calls run outside the lock, and the current closures have no allocating calls or lock-order cycle. If signed addition overflows with checks enabled, panic handling can reenter the allocator with the lock held. Every successful allocation and free takes the lock in unrelated unit tests too, including under nextest. A preempted holder makes contenders spin. | Use nonpanicking counter arithmetic and enable counting only in the isolated memory-test invocation. |
> | Low | `store/handover_memory_tests.rs:103–118` | Directory isolation is partial. | Case names prevent collisions within one run, and the guard handles unwinding. PID reuse can still encounter stale data, and setup silently ignores deletion failure. | Atomically create a unique directory and retain the cleanup guard. |
> | Low | `store/handover_memory_tests.rs:282–313`, Y5.8 | Coverage lost the post-open growth check, and the history claim overstates the evidence. | The fixed allowance can hide a per-block reopen regression at these spans. The history check allows a measured slope of 8 bytes per block, with integer truncation. | Restore the post-open growth check, compare history byte deltas directly, and report the measured tolerance. |
>
> Static review against CW v2026.11.0. `git diff --check` passed. Tests were unrun.

### Responses

All four applied.

- **Medium, the 448 MiB read as an all-in cap: fixed.**
  - Step 8, the README and STATUS now call it the budget for the handover's archive and history work.
  - The exclusion names all of QMDB's memory for the state, including the scratch space for rebuilding it, such as the temporary graft inputs, while syncing and when G4 opens it.
  - The follow-up measurement in STATUS is sized by retained operations as well as accounts.
- **Low, the allocator lock: fixed.**
  - Counting is off until the memory test calls `heap::enable()`, so other tests pay one relaxed load per allocation and never take the lock.
  - The arithmetic under the lock is wrapping, so nothing there can panic.
  - Readings are deltas, so a free of memory allocated before counting began lowers the live count as it lowers the heap.
- **Low, directory isolation: fixed.** Each case creates its directory with `create_dir`, which is atomic, trying the next suffix if the name exists, and never deletes first. The guard removes it on drop and on a panic.
- **Low, coverage: fixed.**
  - The open store's held-heap check is restored: it must grow, by at most 96 bytes per block in total between the fresh runs. Measured: 3,593,352 bytes over 65,792 blocks, about 55.
  - The history check compares byte totals, at most 8 per block. Measured: 67,944 bytes over 65,792 blocks, about 1.
  - The spec reports both measured values.
