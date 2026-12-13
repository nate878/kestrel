You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3 (safety code: G1's executed-state cache).

**What this change is meant to do** (F6's O2; owner, 2026-12-13; decision 0037):
- **The cache.** G1's executed-state cache keeps the whole path from the committed block to the newest certified one. Off that path it keeps at most `MAX_EXECUTED` (32) states, evicting leaves lowest height first as before. Before this change, a straight chain kept its oldest 32 blocks, so every certification past depth 32 executed d − 32 blocks again.
- **The measurement.** It measures the memory the path holds (near-full, empty, and mixed blocks) to propose K for M2's empty-block rule.
- **The record.** It records the owner's F6 plan in decision 0037.

**Review** `git diff m1/pr2c2-kind1-finalization...HEAD`. The base branch is reviewed separately; ignore its changes.

## Check

1. **Eviction** (`crates/execution/src/store/commit.rs`, `evict`).
   - Is every held block's parent still held or committed after any sequence of certifications, commits (`drop_stale`) and forks, as CW requires to stage a child?
   - Can the path walk loop forever, or miss part of the path?
   - Is anything off the path kept beyond the bound, or anything on it evicted?
2. **Which path.** "Newest certified" is the block of the latest successful `certify` call. Are there calls where that is the wrong path to protect, for example:
   - a certification answered early because the block is already held;
   - a block at or below the committed height;
   - a refused block;
   - `deliver`'s own certification of h + 1 (G5 step 3)?
   Would any of those let the path be evicted, or keep a dead branch forever?
3. **Memory.** Does the path's memory stay what one rebuild already held at its peak? Is anything retained after the path's blocks commit, or after a branch switch?
4. **Tests.** Do `certified_path_kept_side_branches_capped` and the rewritten `evicted_state_executed_again` prove the claims, and would they fail under today's eviction? Is the memory measurement sound, including the "held" figure and the claim that the two terms add up?
5. **Spec and docs.** Compare storage's Limits row and G1, the execution README and decision 0037 with the code.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
