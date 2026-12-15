You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 1. This is tests and test tooling only (M1 PR 6f, plan `docs/superpowers/plans/2026-12-14-m1-pr6-node.md` Task 8; PR #96): the M1 scenarios on the real node. No production code changes.

**What it does:** eight scenarios in `sim/src/scenarios/m1_*.rs` (withheld finality, transfers finalize, committee clock jump, kill and committee restart, finalize after execution, restart after repaired commit, restart with empty cache, catch-up), and sim tools: `Home::lan`, `ns::Skew` clock offsets, `ns::Hold` (a member's `marshal-*` syncs held until lifted; `start_sync` returns a spawned waiting handle), `Votes::withhold_finalizes`, `Probe::hold`/`executions`, `Load::spare`. Each scenario was run once with its rule disabled; the failures are in the PR body (`gh pr view 96`). `m1_catch_up` and `m1_restart_with_empty_cache` are nightly only.

**Review** `git diff origin/main...HEAD`.

## Check

1. **Does each scenario test what its doc comment and pass bar claim,** against the spec rule it names (`docs/spec/execution.md` AP1, AP2, AP4, AP5, AP6, BV2, BP2, V2; `docs/spec/storage.md` G4, G5)? Could a bar pass while the rule is broken, or fail while it holds?
   - `m1_finalize_after_execution`: is "no finalize vote for a view certified at or after the hold began" the right observable for "finalize only a durable block", given CW's coded marshal (`marshal/coding/marshaled.rs`, `marshal/core/mailbox.rs` `verified`/`certified`, `marshal/core/durability.rs`)? Does `ns::Hold` (`sim/src/coded/ns.rs`) hold every sync marshal's durability handles wait on, including `start_sync` paths in `commonware-storage` archives and journals?
   - `m1_restart_after_repaired_commit`: restoring an earlier synced copy of the three `marshal-finalizations-by-height-*` partitions as a model of a torn sync (CW `marshal/core/actor.rs:2142-2145`). Is that a state CW could reach, and is anything else in marshal (processed height, other archives) left inconsistent in a way a real torn sync could not produce?
   - `m1_catch_up`: V2's edge found by timestamp (binary search over the retained headers); the member-stop check.
2. **Isolation and determinism:** do the new `Ns` blob wrapper, `Hold` and `Skew` change behaviour for scenarios that never use them? Is anything nondeterministic for a fixed seed?
3. **Flakiness:** fixed waits, timing bars and seeds that could make a PR-suite scenario fail on CI hardware (the sim is deterministic; wall time is not in any bar).
4. A last pass for a High or a behaviour-changing Medium.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040–0050) unless they break a hard rule.

## Output

Keep it under about 450 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
