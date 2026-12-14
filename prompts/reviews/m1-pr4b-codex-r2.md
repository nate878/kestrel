You are reviewing one change to Kestrel, round 2 of 3. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3. This is safety code: M1 PR 4b, admission (T2) and the verification queue and budget (T3).

**Round 1:** round 1's findings and the responses to them are in `prompts/reviews/m1-pr4b-codex-findings.md`. Its fixes are in commit e963c16:
- the budget's burst is `CHECK_BURST` = 2, not the default 2,000. Codex's suggested burst of 1 measured only 1,000 checks a second, because the runtime's timer wakes a waiting verifier once a millisecond;
- "verified" means the verified-ID cache or the pool;
- new tests.

**Review** `git diff m1/pr4a-pool...HEAD`, focusing on `git show e963c16`.

## Check

1. Are round 1's fixes correct and complete?
   - Is a burst of 2 the right reading of T3's "2,000 a second", given a 1 ms timer?
   - Is any second bounded by 2,002?
   - Does checking the pool at both points close the re-check?
2. Is anything else in the diff still wrong: T2's order, T3's caps and fairness, `authorize`'s extraction, the index's digest map, bounds, or panics?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
