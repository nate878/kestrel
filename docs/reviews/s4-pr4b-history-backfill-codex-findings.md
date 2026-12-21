# Codex findings: S4 PR 4b, history sync and backfill (#41)

## Round 1

Reviewer: Codex CLI, read-only, on `s4/sync-history` at `ac9f8d0`. Prompt: `s4-pr4b-history-backfill-codex.md`. The review, verbatim:

> **Verdict: Request changes.** Y2 can accept a bad pin during reuse even when the finalized root matches. Y3 checks parent digests and receipt roots, updates its cursor only after the whole response passes, and bounds header decoding and receipt hashing for the typed inputs.
>
> | Severity | File or rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | High | `history/sync.rs:85–119`, Y2.3, RT2 | Reuse can persist a bad pin and return an MMR that produces invalid proofs. | With 40 leaves held and `b = 24`, CW replaces the boundary pins but loads the existing 32-leaf peak. Changing the pin for leaves 16–23 leaves the tip root unchanged and breaks the proof for leaf 24. An interrupted attempt can also leave peaks built from bad pins, causing an honest retry to fail the root check. | Verify the proof for leaf `b` using its Y3 digest before accepting reused state. If reused state fails validation, discard it and retry fresh with the same inputs before blaming the peer. |
> | Medium | `history/sync.rs:87–92`, failure table | Every `MissingNode` from `init_sync` is blamed on the peer. | With `Some(pins)`, CW checks the count and supplies every boundary position. Its tip reconstruction also reads the local journal and can report `MissingNode` for an absent local node. | Validate pin count before opening storage. Classify missing recovery nodes by source and clarify the failure table. |
> | Low | `store/backfill.rs:79–92`, Y3 | The decoded height is unchecked. | A digest authenticates the encoded height, but the cursor decrements its own height. A parent-linked header at the wrong height would pass given an inconsistent anchor chain. | Require `header.height == height` alongside digest equality. |
>
> The skip count matches all four CW cases: fresh and incompatible skip zero, prune-and-reuse skips the held prefix, and ahead skips the suffix already retained after truncation. On a detected mismatch, successful `destroy` removes both metadata and journal. Cleanup failure returns `Local`. This was a static review.
>
> **Missing tests**
>
> - Correct-count bad pins on reuse, with proof verification at `b`.
> - Partial reuse, ahead truncation, incompatible reset, and an honest retry after an interrupted bad-pin attempt. The existing reuse test only repeats a completed sync.
> - Missing local recovery node classification and a backfill response that crosses the floor after a valid prefix.

### Responses

Each finding was checked against CW v2026.11.0 and fixed test-first. Red is `5deebec`, and the spec is `74270c5`.

- **High, reuse hides a bad pin: confirmed, fixed.**
  - **Cause:** with 40 leaves held and b = 24, a wrong pin of the right count for leaves 16 … 23 was accepted (`Ok` with 40 leaves). The reused tip comes from the held 32-leaf peak, so the root check never sees the pin.
  - **Fix:** nothing is reused. If `init_sync` finds leaves past b, that MMR is destroyed with CW's `destroy` and synced again, so every MMR is built from the pins alone. In a fresh build, each pin is either a peak or under one, so the root check covers every pin.
  - **Why not a proof check at b:** it would also work, but it adds a second check and a retry path. Rebuilding costs one append of X.height − b digests.
  - **Why not removing the partitions:** that would depend on CW's private names, since the journal also creates `-blobs` and `-metadata` partitions.
  - **Test:** `history_sync_never_reuses_earlier_leaves` covers the reviewer's case, an honest sync over another chain's leftovers, and a proof at b afterwards. `history_sync_genesis_empty` also syncs genesis over an earlier attempt.
- **Medium, every `MissingNode` blamed on the peer: fixed.** The pin count is now checked against `nodes_to_pin(b)` before any storage is touched. With the count right and nothing reused, CW can raise `MissingNode` only for the node's own data, so every CW error is now `SyncFailure::Local`. This still meets the owner's rule, because a peer can no longer cause one.
- **Low, the decoded height is unchecked: fixed.** `BackfillReject::Height` is checked after the digest. `backfill_rejects_wrong_height` builds a header claiming height 7, named as the parent of a block at height 3.
- **Missing tests:**
  - Reuse cases: replaced by the never-reuse rule and its test.
  - A response crossing b after a valid prefix: added to `backfill_accepts_chain_down_to_floor`; it is refused whole.
  - A local missing node: with nothing reused, it can arise only from local damage. There is no seam to inject one; the mapping is the default arm.

## Round 2

Reviewer: Codex CLI, read-only, on `s4/sync-history` at `fd3efb1` (prompt: the round-1 diff, the spec edits and this file). The review, verbatim:

> **Verdict — Request changes.**
>
> A successful Commonware `destroy` removes both the metadata and journal. On a fresh non-genesis build, `init_sync` returns exactly `b` leaves. Every supplied pin is then a peak or is hashed into a later peak, and the final root folds all peaks. With valid bounds and exactly the verified suffix, arbitrary pin or digest values cannot cause a CW error. Recovery reads and cleanup I/O can fail locally. The Y3 height check and whole-response rejection both work.
>
> | Severity | File or rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | Medium | [sync.rs:68](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr4b/crates/execution/src/history/sync.rs:68), Y2.1 | Genesis can fail to restart after an interrupted non-genesis sync. | CW `full.rs:573–580` persists the new boundary before resetting the journal. If interrupted there with `b > 0` and an empty journal, ordinary `init` returns `MissingNode` at `full.rs:374–375`. The destroy branch is never reached. | Use a reset-capable open for the genesis staging store. Add a regression for metadata persisted ahead of the journal. |
> | Medium | [sync.rs:64](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr4b/crates/execution/src/history/sync.rs:64), Y2.3 | The new pin-count check can panic on oversized `b`. Range inputs also undermine the blanket local-error claim. | CW requires a valid location before `nodes_to_pin`. With `b = 0`, empty pins and `height > MAX_LEAVES`, `init_sync` returns `LocationOverflow` as `Local`. With genesis, `b = 1` and one pin pass the count check. | Validate bounds before counting pins. Require `b = 0` and empty pins for genesis. Reject invalid peer-supplied ranges before CW. |
> | Medium | [sync.rs:109](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr4b/crates/execution/src/history/sync.rs:109) | The existing append loop consumes excess digests until exhaustion. | Chunking bounds memory only. At `b = MAX_LEAVES − 1`, a second digest can reach CW’s invalid-size panic before the final check. | Append at most `height − b` digests and reject a short suffix or one extra item. |
> | Low | Y3 | The new height wording omits the anchor case. | `Backfill::new` seeds the cursor with X’s own height and digest. There is no accepted successor for X. | Require the first header to match X, then apply the parent and height checks to each predecessor. |
>
> All nine focused tests passed using the existing test binary.

### Responses

All four findings were fixed test-first. Red is `42182a3`, and the spec is `70c0447`.

- **Medium, genesis after an interrupted sync: fixed by construction.**
  - Genesis no longer calls plain `init`. It goes through CW's `init_sync` over 0..1, whose reset handles a directory in any state an earlier attempt left. If that finds a leaf, the MMR is destroyed and synced again, and no leaf is appended.
  - **Test limits:** `history_sync_after_interrupted_sync` stops a sync with an injected removal fault, then syncs to X and to genesis. Plain `init` also opened that directory, so it is not the reviewer's interruption point. (Round 3 corrected where the fault fires, and added a regression for the reviewer's state.)
- **Medium, bounds can reach CW or panic: fixed.** The range b..max(X.height, 1) must be non-empty, and X.height must be a valid CW location, before the pins are counted. A failure is `Error::SyncRange`, the node's mistake rather than the peer's. This also refuses genesis with b = 1 and one pin. `history_sync_refuses_bad_bounds` covers a height of u64::MAX with b = 0 and with b near it, genesis with b = 1, and b = X.height.
- **Medium, unbounded digests: fixed.** At most X.height − b digests are appended. Fewer, or one more, is `Error::SyncDigests`, also the node's mistake (`history_sync_takes_exactly_the_suffix`).
- **Low, Y3 wording: fixed.** Y3 now says the first header is X itself, by its digest, and each one after it must match the parent digest and height of the one before.
- **Mutation checks:** each guard turns a test red when removed. An explicit `b == 0` check at genesis was redundant with the range construction, and was dropped.

## Round 3

Reviewer: Codex CLI, read-only, on `s4/sync-history` at `d738fa8` (prompt: the round-2 diff, the spec edits and this file). The review, verbatim:

> **Verdict — Approve with fixes.**
>
> The genesis fix is sound for the earlier-attempt states reviewed. Commonware replaces a persisted boundary and stale pins, even when the boundary is ahead of the journal. If the capped open retains one leaf, the wrapper destroys and reopens the store. Successful genesis sync returns zero leaves and the empty root. Range validation rejects every invalid `b` or height before pin counting. Y3 now matches the backfill cursor. All 12 focused tests passed using the existing binary.
>
> | Severity | File or rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | Low | [sync.rs:98](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr4b/crates/execution/src/history/sync.rs:98) | A non-fused iterator can pass after yielding a short suffix. | With two expected digests, `Some(a), None, Some(b), None` can pass. Work remains bounded. `got` for an overlong suffix is a lower bound. | Fuse the iterator and label the overlong count as “at least.” |
> | Low | Y2.1, Y2.3, STATUS | The spec overstates what Commonware clears and when digest validation happens. | `init_sync(0..1)` can retain a leaf. The wrapper removes it. Digest count is checked during and after appends. | Describe the wrapper cleanup and bounded streamed count check. |
> | Low | [sync_tests.rs:202](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr4b/crates/execution/src/history/sync_tests.rs:202) | The test and review response misidentify the interruption point. | The removal fault fires after Commonware persists both the boundary and the journal’s clear intent. Ordinary recovery can complete that intent. | Correct both descriptions and add a regression with a durable boundary and no clear intent. |

### Responses

All three Lows were fixed. Spec `6615d86`, red `f923758`.

- **Low, non-fused iterator: fixed.** The digests are fused, so a suffix that ended stays ended. `history_sync_short_suffix_stays_short` yields 15 digests, `None`, the 16th, then `None`; it is now `SyncDigests { expected: 16, got: 15 }`. An overlong count is labelled: `got` is at most `expected + 1`, and the message says "not more".
- **Low, spec overstates the reset: fixed.** Y2.1 now says `init_sync` replaces a persisted boundary and pins, and that a still-held leaf is removed by the same destroy-and-resync as Y2.3. Y2.3 says the count is checked as the digests are appended, reading at most one past the suffix. STATUS matches.
- **Low, interruption point misnamed: fixed.**
  - The fault-injected test's doc now says its fault fires after CW persists the boundary and the journal's clear intent.
  - `history_sync_after_boundary_ahead_of_journal` builds the reviewer's state:
    1. 8 held leaves;
    2. their metadata replaced by another sync's metadata, which has a boundary at 24 and no clear intent;
    3. a check that plain `init` fails with `MissingNode`.
  - Syncs to X and to genesis from that state succeed.
  - On `fd3efb1`'s genesis path the test fails with `MissingNode(Position(46))`, which confirms the round-2 Medium and its fix.
  - It copies the metadata partition by Kestrel's own name (`{prefix}-history-pins`), not a CW-private one.

