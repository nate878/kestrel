You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 3 of 3, the last (safety code: G1's executed-state cache).

**The change** (F6's O2, decision 0037): G1's cache keeps the whole path from the committed block to the newest block a certification executed, plus at most 32 states off it. Your round-1 and round-2 reviews and the responses are in `prompts/reviews/m1-o2-codex-findings.md`.

**Review** the round-2 changes in `git diff 6f8a4bb..HEAD`, then `git diff origin/main...HEAD` as a whole for anything earlier rounds missed.

## Check

1. **Round 2's fixes.** Decision 0037's scope for K's 3.3 GB and F6 staying open; the memory lifetimes and the branch switch's peak; the stopping rule as stated in `evict`, `MAX_EXECUTED`, the `pending` field, storage's Limits row and the README. Is each now right at the pin and in the code?
2. **The new test steps:** the hit asserted on its own, and the refusal after the ancestors were executed again.
3. **Anything new** in the whole diff.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
