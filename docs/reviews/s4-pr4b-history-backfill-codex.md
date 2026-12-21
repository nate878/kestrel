# Codex review: S4 PR 4b, history sync and backfill (diff mode)

**Mode:** diff. Review `git diff origin/s4/sync...HEAD`. The PR is stacked on PR 4a (#40).
- `crates/execution/src/history/sync.rs`: `History::sync` (Y2) and `History::pins`;
- `crates/execution/src/store/backfill.rs`: `Backfill` (Y3 headers and receipts);
- their tests;
- the storage spec's Y2 and Y3 edits.

**Spec:** `docs/spec/storage.md`: Y2, Y3, the Limits row for backfill responses, and the failure table. Also wallet-trust RT0–RT3. CW is pinned at v2026.11.0: `merkle/persisted/full.rs` (`init_sync`, `pinned_nodes_at`, `destroy`).

**Background.**
- Peers and the network transport come with M1. Here, pins and responses are plain values the caller fetched.
- Writing the synced pieces into a `Store` that G4 opens ("activation") is not part of this PR. It is an open owner decision.
- The finalizations' backfill is proposed for M1, with marshal.
- Owner rule: peer-caused errors (for example bad pins, or a `MissingNode` caused by them) mean "reject the peer and try another", never corruption. A local storage error is the node's.

**Please check:**
1. Y2:
   - Can any peer-supplied pin make the node treat its own storage as corrupt, panic, or accept a wrong MMR?
   - Is the reuse of held leaves (skipping their digests) correct for every CW `init_sync` case: fresh, prune-and-reuse, ahead, incompatible?
   - Is the discard on a failed check complete?
2. Y3:
   - Can a response get a block accepted that does not hang from X, or whose receipts do not match its header?
   - Does a refused response leave the backfill unchanged?
   - Are the bounds (1 to 256 blocks, receipts per block) enforced before any unbounded work?
3. Do the tests check what their names claim? Is there a peer-input path that is untested?

**Output** (about 400 words at most):
1. Verdict: approve, approve with fixes, or request changes.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix. An empty table is fine.
3. Missing tests: one line each.
