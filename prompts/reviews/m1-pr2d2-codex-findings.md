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

## Round 2

Prompt: `m1-pr2d2-codex-r2.md`, at commit 58e8fa2. Output, verbatim:

**Verdict — approve with fixes.** The walk is correct under the documented retention contract. The remaining fixes are documentation.

`certify_input` appends one successfully executed block per height, oldest first. The ancestry walk checks each parent’s height and digest before reversing the chain. Subtracting the first height gives the exact slice index, and the lookup checks both height and digest. The final match breaks before the next lookup. Empty blocks may hash the parent already loaded for BV1, but V2 makes no ancestor lookup. [Certification](crates/execution/src/store/commit.rs:109) · [V2 walk](crates/execution/src/store/recent.rs:30)

With intact storage, verified finality, and a compliant floor, I found no network-input path to corruption **inside the walk**. G1 anchors replay, leaf eviction and `drop_stale` preserve cache parent closure, and handover binds each backfilled height and digest to X. Commonware `2a4fd93` dispatches finalized blocks in order behind its durability barrier. Its archive reads by index and prunes whole sections below the cutoff. An ordinary V2 miss refuses certification and becomes corruption on finalized delivery under BV3. The walk is deterministic, with bounded transaction storage and at most 12,000 headers inspected. [Marshal](vendor/commonware-consensus/src/marshal/core/actor.rs:1921)

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | Execution V2:84,89 and execution README:66 | The docs conflate eligible ancestors with headers the walk must inspect. | The walk can fetch the first expired header to check its timestamp, even after a gap longer than an hour. At 50 ms spacing, 11,999 ancestors can qualify and the 12,000th can be read. A missing or mismatched header at any required hop is corruption. | State both bounds and describe corruption in terms of required lookups. |
| Low | Storage R3:223 and `Handover::begin`:126 | The caller’s floor is imprecise. | `retention` guarantees G5’s window and can preserve a deeper caller-supplied floor. The 12,000-height margin is sufficient, and a shallower floor can fail when a lookup needs an omitted header. | State `b ≤ tip.saturating_sub(12_000)` at prune or handover, using X as the handover tip. |

`replayed_ancestor_held_to_recent` isolates the replay refusal. After restart, `b2` has the invalid reference and `b3` has a valid one. The assertions cover an empty cache and unchanged WAL head. Test execution and the named simulation scenarios are **unverified**.

**Missing tests**

- After handover and pruning, certify and deliver uncached blocks referencing the oldest eligible ancestor.
- Verify that a final match and an empty transaction list both skip a lookup into an unavailable older height.

## Round 2 responses

No High and no Medium: no further round (owner's stopping rule).

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Low | Eligible ancestors conflated with headers read | **Yes.** | Execution V2 states both: 11,999 candidates, and up to 12,000 headers read, the first outside the window read to learn that it is. Corruption is stated for a header the walk must read. The README and `recent.rs` say the same. | None. |
| 2 | Low | The caller's floor imprecise | **Yes.** | Storage R3, `prune_retained`'s and `Handover::begin`'s docs state b ≤ `tip.saturating_sub(12_000)`, with X as the handover's tip. | None. |

**Missing tests:**
- The final match and an empty block reading nothing below: `walk_stops_at_the_oldest_retained` (after a prune to 8, a block naming height 8 certifies and finalizes, then an empty block). With round 1's loop exit reverted, it halts as corrupt reading height 7, so round 1's Low fixed a reachable halt, not only a wasted read.
- After a handover: not added (PR 8's state sync, `m1_state_sync`).

