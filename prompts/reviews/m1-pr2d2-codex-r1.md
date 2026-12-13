You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3 (safety code: transaction validity in block execution).

**What this change is meant to do** (M1 PR 2d2; plan `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md`, PR 2d and decision D-5):
- **V2** (`docs/spec/execution.md`): every transaction's `recent` names an ancestor of its block, genesis included, less than 600,000 ms older.
- **D-5's walk** (`store/recent.rs`): before a real block executes, the store walks parent links from its parent, through the blocks this certification executed (`lineage`), G1's cache, then the retained-block archive by height, until each `recent` is found or an ancestor leaves the window. A miss is `Reject::Invalid(BlockReject::Recent { index })`; in delivery, corruption (BV3). A committed ancestor in the window that the archive lacks, or whose stored header is another block's, is corruption, so the caller of `prune_retained` must keep the 12,000 heights below the tip.
- PR 3's in-memory index of the last hour replaces the walk later; out of scope here.

**Review** `git diff origin/m1/pr2d-block-validity...HEAD`. The base branch is reviewed separately; ignore its changes.

## Check

1. **Correctness of V2.** Is every path that executes a real block (certification, ancestry replay, delivery without a cached state) checked? Is the window exact (599,999 in, 600,000 out)? Can a non-ancestor ever be accepted, or an ancestor refused, for example across a branch switch, a restart, a commit between certifications, or a cache eviction?
2. **Corruption versus refusal.** Can network input (a certified block, its ancestry, or a delivered block) make `ancestor` return `Error::Corrupt` while the store's retention covers the window? Check the cache's parent closure, G1's foreign-branch refusal, `drop_stale`, and what the archive holds at and below the committed height, including after a handover and a prune.
3. **Determinism and bounds.** No clock, floats or hash-map order. Is the walk bounded by the window and BV1's spacing for every input? Any unbounded allocation from network input?
4. **Tests, spec and docs.** Do `recent_window` and `recent_must_be_ancestor` prove V2's claims? Compare execution V2, storage G1 and G5, the execution README, `prune_retained`'s doc and STATUS with the code.
## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
