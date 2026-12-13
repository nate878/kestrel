You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff (round 2 of at most 3).

**Context:** M1 PR 2a, per `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md`. Your round 1 and the responses are in `prompts/reviews/m1-pr2a-codex-findings.md`. 2a is now stacked on branch `m1/state-keys` (PR #59), the owner's fix for your first High: every state key is `H(tag, …)` (execution A2, decision 0035). Codex has already approved #59, so review only 2a.

**Review** `git diff origin/m1/state-keys...HEAD`. Read:
- `docs/spec/execution.md` (Definitions, A1, A2, Genesis state);
- `docs/spec/protocol.md` (Genesis, P2, P5);
- `docs/spec/consensus.md` W1.

## Check

1. **Round 1's findings.** Are they closed?
   - The alias: `leaf_key` is tagged, and `every_state_key_is_tagged` covers the alias as an account and as a payout.
   - `Store::create` takes the body's bytes and decodes them before W1 and before any storage. `members()` rechecks the head and exact fill.
   - The CI guard reads Cargo's resolved `{f}` feature list.
2. **New problems.** Did the fixes introduce any? In particular:
   - Is anything reachable before the decode that touches storage or allocates without a bound?
   - Is the auditor check in `genesis_committee_must_pass_w1` meaningful?
   - Can the guard's regex miss `test-utils` in any `{f}` form Cargo prints, or fail open under `set -euo pipefail`?
3. **Tests.** Do the new tests prove what they claim? Is anything from round 1's "Missing tests" still missing?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 600 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
