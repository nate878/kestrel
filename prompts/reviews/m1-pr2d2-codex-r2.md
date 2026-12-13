You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3 (safety code: transaction validity in block execution).

**What this change is meant to do** (M1 PR 2d2; plan `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md`, PR 2d and decision D-5):
- **V2** (`docs/spec/execution.md`): every transaction's `recent` names an ancestor of its block, genesis included, less than 600,000 ms older.
- **D-5's walk** (`store/recent.rs`): before a real block executes, the store walks parent links from its parent, through the blocks this certification executed (`lineage`), G1's cache, then the retained-block archive by height, until each `recent` is found or an ancestor leaves the window. A miss is `Reject::Invalid(BlockReject::Recent { index })`; in delivery, corruption (BV3). A committed ancestor in the window that the archive lacks, or whose stored header is another block's, is corruption, so the caller of `prune_retained` must keep the 12,000 heights below the tip.
- PR 3's in-memory index of the last hour replaces the walk later; out of scope here.

**Review** `git diff origin/m1/pr2d-block-validity...HEAD`. The base branch is reviewed separately; ignore its changes.

**Review** `git diff origin/m1/pr2d-block-validity...HEAD`. The base branch is reviewed separately; ignore its changes.

Round 1 approved it with fixes. The findings and responses are in `prompts/reviews/m1-pr2d2-codex-findings.md`, and the fixes are in commit 9015234 (`git show 9015234`).

## Check

1. **Round 1's fixes.** Is `ancestor`'s offset lookup into `lineage` correct, given how `certify_input` builds `executed` (one block per height, oldest first)? Can the offset ever pick a block of another height or miss one that is there? Does the walk now stop as soon as every `recent` is found, and still read nothing it should not when a block has no transactions?
2. **The retention floor.** Round 1's handover Medium is documented, not enforced (storage R3's new V2-floor line; `Handover::begin`'s doc); enforcement is left to the owner. Is the documentation exact? Is there any path, other than a node supplying a b shallower than R3 states, by which network input reaches `Error::Corrupt` in the walk?
3. **Anything round 1 did not cover**, across round 1's checklist.
4. **Tests and docs.** Does `replayed_ancestor_held_to_recent` prove what it claims? Compare execution V2 and storage R3 with the code.
## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
