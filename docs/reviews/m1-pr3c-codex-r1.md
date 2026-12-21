You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: block production. The diff includes a spec rule the owner approved in the PR 3 plan (#72).

**What this change is meant to do** (M1 PR 3c; plan `docs/superpowers/plans/2026-12-13-m1-pr3-recent-index-and-building.md`, PR 3c; execution spec BP1 and the new BP3; decision 0038, D-2 and K):
- **BP1:** `kestrel_node::propose::timestamp(clock, parent_ms)` waits on Commonware's `Clock::sleep_until` until `parent_ms + 50`, then returns `max(now, parent_ms + 50)`. It returns `None` when the sum or the `SystemTime` overflows. The store and the ledger never read a clock.
- **BP3:** `Store::build` takes no transactions when the block's height less the store's committed height exceeds `EMPTY_PAST` = 256 (K, owner-approved).
  - It is counted from the committed height, never above marshal's finalized height (D-2).
  - It binds honest leaders only, and changes no validity rule.
- **Docs:** the spec, the READMEs, STATUS, and PR 6's carried requirements (the sim checks BP3; the pool is T5's).

**Review** `git diff m1/pr3b-builder...HEAD`. 3b (#74) is the base, under separate review.

## Check

1. **BP1.** Does `timestamp` always give a time BV1 accepts on that parent (at least 50 ms later)? Can it panic, overflow or sleep unboundedly for any `parent_ms` (a parent's time is certified input)? Is the deterministic test sound?
2. **BP3.**
   - Is the rule exactly the spec's (heights K and K + 1)?
   - Can it make an honest leader propose an invalid block, or keep a node from ever proposing a non-empty block once finality resumes?
   - Is the restart case (the path rebuilt from ancestry) handled?
3. **Docs and tests.** Do `proposal_timestamp` and `empty_past_k` prove the rules? Do the spec's BP1 and BP3, the READMEs, STATUS and decision 0038 match the code?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
