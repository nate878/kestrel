# M1 PR 2d2: Codex findings

Safety code: 3 rounds at most. Prompts: `m1-pr2d2-codex-r1.md` and the later rounds.

## Round 1

Prompt: `m1-pr2d2-codex-r1.md`. Output, verbatim:

**Verdict: approve with fixes.**

Certification, ancestry replay, and uncached delivery all run V2 after BV1. The 599,999 ms and 600,000 ms boundaries are correct. G1 anchors ancestry to the committed branch, eviction removes only leaves, and `drop_stale` preserves parent closure. With the documented 12,000-height retention margin, I found no network-input path to `ancestor` corruption. I checked Commonware at `2a4fd93`: marshal dispatches finalized blocks in height order behind its durability barrier, and the prunable archive reads by height and prunes whole sections below its cutoff. V2 adds no clock reads, floats, hash-map ordering, or unbounded allocation. The existing replay allocation is tracked as F6 in the base.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `store/recent.rs:59–63` | Replay lookup is quadratic in the window. | Each hop scans `lineage` again from the newest entry. A near-full window can require roughly 72 million lineage comparisons for one block. | Index the contiguous lineage slice by height offset and verify the digest. |
| Medium | `store/handover.rs:138–146`, R3/Y5 | The V2 retention precondition is missing from the handover API and storage spec. | Handover accepts a floor four heights below X. The next block can validly reference X−5 and hit `Error::Corrupt`. README, `prune_retained`, and STATUS describe the larger margin. | Document the V2 floor in R3/Y5 and reject shallow handovers before backfill. |
| Low | `store/recent.rs:33–38` | The walk fetches another header after the final match. | It can read and decode an archive entry, receipts included, after V2 is decided. | Break immediately when `wanted` becomes empty. |
| Low | Execution V2, line 87 | The spec describes PR 3’s index as current behavior. | This diff walks the replay lineage, cache, and archive directly. | Mark the index as planned and describe the current walk. |

**Missing tests**

- Replay an ancestor with invalid `recent` after eviction and assert certification refuses it without caching the replay.
- After handover and prune, certify and deliver an uncached block referencing the oldest eligible retained ancestor.
- Assert the walk stops reading immediately after the final match.

`recent_window` covers both timestamp edges and delivery corruption. `recent_must_be_ancestor` covers sibling refusal, restart replay, and cache-to-archive transitions after commits. Test execution and the spec’s named M1 simulation scenarios remain **unverified**.

## Round 1 responses

No High.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | Replay lookup quadratic in the window | **Yes:** each hop scanned `lineage` from its newest entry. | `lineage` holds one block per height, oldest first (G1's walk checks each height), so `ancestor` takes its block at `height` by offset and checks the digest. O(1) per hop. | None. |
| 2 | Medium | V2's retention precondition missing from handover and the storage spec | **Yes:** `Handover::begin` accepts b up to X − 4, and `retention` keeps only G5's window, so a valid block at X + 1 naming X − 5 stops a node whose b was that shallow. | Documented: storage R3 states V2's floor (the node's b keeps the 12,000 heights below the tip at a prune and a handover; decision 0033's retention does), and `Handover::begin`'s doc says so too. **Enforcing it in storage is the owner's call** (R3's `retention` window is an owner rule of 2026-12-13): raising it from 4 to 12,000 heights would make `retention` and `begin` refuse a shallow b, but the handover tests' fixtures (X ≈ 9, b = 5) would then all run at b = 0, losing the pinned-node path, unless the window is made smaller for tests. | **Added:** R3's V2-floor line (documentation of decision 0033's rule). |
| 3 | Low | The walk reads one more header after the last match | **Yes.** | The loop breaks as soon as every `recent` is found, before reading the next ancestor. | None. |
| 4 | Low | Spec V2 describes PR 3's index as current | **Yes.** | V2 now states the walk until PR 3, then the index from PR 3. | None. |

**Missing tests:**
- An ancestor with an invalid `recent` replayed after eviction: `replayed_ancestor_held_to_recent` (cached only through the executed-block form, refused when a restart makes the store execute it again; nothing held or written). It fails with V2's check removed.
- A handover and a prune, then an uncached block naming the oldest eligible ancestor: not added. A handover with real blocks needs PR 8's state sync; the spec names `m1_state_sync` for it.
- The walk stopping after the last match: no observable effect without a read counter, which would be a test-only hook; the change is the loop's exit condition.

