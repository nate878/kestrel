You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3. This is safety code: the validator's consensus engine wiring (M1 PR 6d).

**Round 1** (`prompts/reviews/m1-pr6d-codex-r1-output.md`) rejected the PR. The dispositions are in `prompts/reviews/m1-pr6d-codex-findings.md`:
- **Finding 1** (restart after state sync needs genesis) is confirmed. It is not reachable before PR 8 wires state sync, and in this PR it ends in a safe stop. It is recorded for the owner's decision (decision 0047, Consequences; STATUS; plan PR 8). Do not re-raise it unless something in this PR makes it reachable now, or makes the stop unsafe.
- **Finding 2** is fixed: every component now runs inside the engine task, and the first to end ends the task with a `Stop`.
- **Finding 3** is answered with no change.
- **Findings 4 and 5** are folded into the docs.

**Review** `git diff origin/main...HEAD`, focusing on `git diff 09ab9c5..HEAD`.

## Check

1. Is finding 2 resolved?
   - Does aborting the handle stop every task the engine started?
   - Does the end of delivery, marshal, the shard engine or Simplex end the task with a `Stop`?
   - Is anything still spawned outside the engine task, such as the resolver's tasks?
   - Can the test fail?
2. Is finding 3's answer correct against the root `CLAUDE.md` and the pinned CW source?
3. A pass over the whole PR for a High or a behaviour-changing Medium that round 1 missed.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040, 0041, 0043, 0045, 0046) unless they break a hard rule.

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
