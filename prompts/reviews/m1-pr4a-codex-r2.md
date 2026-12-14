You are reviewing one change to Kestrel, round 2 of 3. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3. This is safety code: M1 PR 4a, the T4 caches and T5 pool, and `Store::build` taking its pool as an iterator.

**Round 1:** round 1's findings and the responses to them are in `prompts/reviews/m1-pr4a-codex-findings.md`. Its fixes are in commit 75512ac:
- `Expiring` is ordered by (insertion time, count) for both expiry and eviction;
- `build` reads its pool only after the parent, BV1's header items and BP3;
- the pool checks its arrival counter and `tip_ms + 50`;
- new tests.

**Review** `git diff origin/main...HEAD`, focusing on `git show 75512ac`.

## Check

1. Are round 1's fixes correct and complete?
   - Does `Expiring` now keep both "never early" and "at most `ttl`" under any sequence of `now` values, and its cap?
   - Is `build`'s pool truly unread on every refused path and past K, and read exactly once otherwise?
2. Is anything else in the diff still wrong: bounds, index consistency, ordering, or panics?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
