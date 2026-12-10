# Codex review: S1 PR 4, Patch 4 stop on conflicting own votes at replay (diff mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff

**What this change is meant to do:** S1 pull request 4 of 5. It adds `vendor/commonware-consensus.patches/0004-replay-conflicting-own-votes.patch` and applies it to the vendored crate on top of Patch 3. `scripts/vendor-check.sh` (F1) checks that the vendored tree is exactly the published crate plus both patches. The first commit is the red state: the spec's unit tests, of which the two conflict tests fail.
- **R1:** `Round::replay` (`simplex/actors/voter/round.rs`) keeps the proposal of the first replayed own notarize and of the first replayed own finalize, in two new fields. A later replayed own vote of the same kind with a different proposal panics ("replayed notarize conflicts with local notarize", "... finalize ... finalize"). The same proposal twice is allowed.
- **R2:** certificates are not compared with own votes. A replayed notarization or finalization for another proposal still only sets its broadcast flag, as before.
- **R3:** scope is the rounds replay restores; the voter's unchanged replay loop skips artifacts at or below the replay floor (`voter/actor.rs`, `if artifact.view() <= replay_floor { continue; }`).

Check especially:
- that the new check runs on every replay path for own notarizes and finalizes, and only at replay: no live path (vote construction, `record_verified`, batcher input) reads or writes the new fields;
- that it cannot fire on a journal the pinned voter can legitimately write. Can the voter, across restarts, journal two own notarizes or two own finalizes for one view with different proposals? Consider a restart between signing and journaling, a replayed certificate that replaces the slot's proposal (`restart_equivocation_*` tests), a twins setup, and the handoff and same-term finalize paths. Cite the code that prevents each;
- that the comparison is by `Proposal` (round, parent, payload) and that this is the right granularity: could two journaled own votes differ only in a field that does not make them conflicting?
- that a panic here stops the node: the voter actor's panic is not caught (`catch_panics` false) and is not turned into missing data or success (hard rule "corruption stops the node"). Mark the runtime setting "unverified" if the node crate does not yet set it;
- that the tests are non-vacuous: each conflict test checks both orders and the exact message; the "ok" tests cover the same vote twice, a notarize and finalize for one proposal, and own votes beside certificates for another proposal in both orders;
- R3 has no unit test; T13 in PR 5 covers a pair above the floor. Should a test that a pair at or below the floor does not stop the node be added, and where?
- that the patch header and `vendor/commonware-consensus.patches/README.md` describe the change accurately.

**Attached:**
- `CLAUDE.md`, `vendor/README.md`, `vendor/commonware-consensus.patches/README.md`
- the spec pages this touches: `docs/spec/consensus.md`, rules F1–F2 and R1–R3, the patch table, the failure-handling row, the replay paragraph of the security argument, T13 and upstream issue draft 3
- decision `docs/decisions/0010-*.md`
- the diff, from `git diff main...HEAD -- . ':!vendor/commonware-consensus.patches/0004-replay-conflicting-own-votes.patch'`. The patch file repeats the vendored diff; review its header separately with `git show HEAD:vendor/commonware-consensus.patches/0004-replay-conflicting-own-votes.patch | sed '/^diff --git/,$d'`.
- the test results from the pull request description

## Check

1. **Correctness against the spec.** In diff mode, does the code do exactly what the spec says, no more and no less? In spec mode, is every rule precise, testable and complete?
2. **Safety.** Does anything weaken a hard rule in `CLAUDE.md`? Pay most attention to:
   - signing durability;
   - quorum;
   - finalizing only executed and stored blocks;
   - signature formats;
   - determinism;
   - corruption handling;
   - bounds on network input.
3. **Failure paths.** Check crash at each write, malformed input, timeouts, resource exhaustion, and differences between Linux and Windows.
4. **Tests.** Does every safety rule touched have a failing-first test, vector or model case? Is anything untested that should be?
5. **Simplicity.** Is anything more complex than it needs to be, or duplicated, or abstracted without two real uses?

## Rules

- Verify against the attached files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1.
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
