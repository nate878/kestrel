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
