You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3 (safety code: G1's executed-state cache).

**The change** (F6's O2, decision 0037): G1's cache keeps the whole path from the committed block to the newest block a certification executed, plus at most 32 states off it. Your round-1 review and the responses are in `prompts/reviews/m1-o2-codex-findings.md`.

**Review** the round-1 changes in `git diff 8f972d6..HEAD`, then `git diff origin/main...HEAD` as a whole for anything round 1 missed.

## Check

1. **Finding 1's response.** The path now moves only on a certification that executes. A hit, a committed block's recheck and a refusal leave the cache as it is. Is that sound? Can it keep a dead branch's path forever, or evict a path a later certification needs? Is it stated the same way in the code, storage's Limits row, the README and decision 0037?
2. **Finding 2's re-measurement** (`rebuild_memory_tests.rs`). Are the held and peak baselines right now? Does decision 0037's model (12.8 MB × K + 65 B × d²) follow from the printed figures, and is K = 256 at about 3.3 GB stated with the right caveats?
3. **Finding 3's documentation.** Are decision 0037's statements on memory lifetimes after commits and during a branch switch right at the pin?
4. **The new test steps** in `certified_path_kept_side_branches_capped`: does each prove its claim, and would the partial-commit step fail under the old eviction?
5. **Anything new.**

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
