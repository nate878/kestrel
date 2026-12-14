# Upstream issue and offered PR: deferred verifications outlive Simplex's request

Filed by the owner as commonwarexyz/monorepo#6241 (2026-12-14); the PR below is offered there. This is F6's O5, found by Codex in M1 PR 6a's round 3. Kestrel carries the fix as Patch 7 (consensus spec E1; decision 0044) and drops it when upstream merges an equivalent change. The PR's diff, against CW main `945f8921c`, is `cw-dropped-verification-pr.patch` beside this file. It applies with `git apply`, its four tests pass there, and so does main's marshal suite (640 tests).

---

## Issue

**Title:** consensus/marshal: certification gates are bounded only by finalization, so deferred verifications accumulate during a finality stall

**Body:**

Version: v2026.11.0 (`2a4fd93`); the code is unchanged on main (`945f8921c`), where it moved under `simplex/marshal`.

**What happens.**
- `Marshaled::verify` for a coded proposal starts `deferred_verify` and keeps its receiver in the certification gates (`marshal/coding/marshaled.rs:1004-1013`). This is deliberate: nullification drops Simplex's verify receiver without cancelling the task, so that `certify` can use the result later.
- A gate leaves only when a certification claims its round (`Gates::claim`), a finalization passes it (`Gates::retain_after`), or its epoch retires (`marshal/application/gates.rs:159-203`).
- During a finality stall within one epoch, only the claim applies, and only to rounds that are certified. Every other view whose proposal reached `verify` keeps its task, and the block it holds, alive until the task completes, and its gate until finality resumes. Any application work those tasks wait on stays alive too.
- So the backlog grows with the stall's length. For an application whose verification serializes on one resource, such as a state store, the backlog also competes with the current view's verification.

**Expected.** A bound on the gates that does not depend on finalization. The voter's activity floor follows finalization, so it cannot serve as the bound.

**Proposed fix** (PR offered below): keep at most `MAX_GATES` gates, and drop the lowest round's when one more is registered.
- **The cancelled verification stops:** a deferred verification behind a dropped gate stops at its next wait, which selects on its sender's `closed()`. This holds for coded `deferred_verify`, the re-proposal path, and standard deferred's `await_and_validate_parent` and `run_app_verify`. A candidate store or resolver fetch already started completes; a staged proposal still waits for its ack.
- **The round still certifies:** if Simplex later certifies it, `certify` finds no gate and verifies from the block's embedded context (`certify_from_embedded_context`). That is the path every gate already takes after an unclean restart. Inline fetches and persists the block, as after a restart.
- **Claimed gates are untouched:** `claim` removes a gate before driving it.
- **A staged proposal keeps its block:** its gate counts toward the cap, and `stage` may drop it on admission, but its block and ack stay staged, so the lock-in broadcast or `claim` still persists it.

Observations from a 7-validator simulation, including a 5-minute finality stall with a restarted validator: with the cap at 16, no gate was evicted. With it at 4, 5 gates were evicted in the stall, none of them later claimed. These are measurements, not a bound: a delayed notarization or an uncertified parent can postpone a claim while later gates arrive, and the cap then costs a re-verification. We use 16.

## PR

**Title:** consensus/marshal: keep at most 16 certification gates

**Body:**

Closes #6241.

`Gates` keeps at most `MAX_GATES` (16) unclaimed certification gates. Registering one more, through `insert` or `stage`, drops the lowest round's gate. A deferred verification behind it stops at its next wait. Certifying that round later takes marshal's existing restart path.

Tests:
- `test_gates_past_cap_drop_the_lowest_round`: the lowest round, not the oldest insert, is dropped, whichever path registered it, and its task's sender sees the receiver gone.
- `test_coding_gate_cap_cancels_verification`: with a verification that never resolves, the cap cancels it, and a later `certify` starts a new one from the embedded context. Making the test's `gates()` accessor generic over the application lets it use `RecordingVerifyingApp`.
- `test_coding_gate_cap_round_still_certifies`: a round whose gate was dropped still certifies.
- `test_gate_cap_keeps_staged_block`: a staged proposal's gate is dropped, but a later claim still persists its block.

All four fail without the cap. The marshal suite passes.

Open to a configurable bound (a `MarshaledConfig` field) if you prefer one to a constant.
