You are reviewing one change to Kestrel, round 2 of 3. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3. This is safety code: M1 PR 3b, the leader's block builder (BP2), with the ledger's `execute` rebuilt on an incremental `Execution`.

**Round 1:** round 1's findings and the responses to them are in `prompts/reviews/m1-pr3b-codex-findings.md`. Its fixes are in commit 44e2085:
- `apply` takes the running tip sum and checks it after its reads and checks, before its writes;
- `Head`'s `Ord` has full tie-breakers;
- new tests: the corrupt sender behind an overflowing tip, the order cases, `builds_on_a_cached_parent`, and a parent below the committed tip.

Medium 2 (the pool's bound is network T5's, in PR 4) and Low 3 (context length) are answered there, not changed.

**Review** `git diff m1/pr3a-recent-index...HEAD`, focusing on `git show 44e2085`.

## Check

1. Does `execute` now give exactly the old code's verdicts, indices and errors for every input, corrupt state included (compare with `git show m1/pr3a-recent-index:crates/execution/src/ledger/execute.rs`)?
2. Does `push` leave the overlay, receipts and tip sum unchanged on every `Err` and every `Ok(Err)`?
3. Is anything else in the diff still wrong: determinism, BV1/V validity of built blocks, bounds, or panics?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
