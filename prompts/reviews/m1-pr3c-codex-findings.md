# M1 PR 3c: Codex findings

Safety code: 3 rounds at most. Prompts: `m1-pr3c-codex-r1.md` and later rounds.

## Round 1

Prompt: `m1-pr3c-codex-r1.md`, at commit 74aa243 (its prompt committed on top). Reviewer: Codex CLI 0.172.0 (`codex exec -s read-only`, run locally; tests not run, read-only sandbox). Output, verbatim:

**Verdict: approve with fixes.** Keep block production gated on the BP1 fix.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `crates/node/src/propose.rs:14` | BP1 can wait for decades and still return before the requested wall-clock deadline. | Commonware `2a4fd93`, `runtime/src/tokio/runtime.rs:715–720`, converts the deadline to a relative sleep. Locked Tokio 1.54.1 caps that sleep at 30 years (`time/mod.rs:87–90`). The helper then returns the future timestamp. Marshal cancels the build when Simplex drops the proposal receiver (`marshal/application/build.rs:225–249`), which mitigates the wait in consensus. | Apply the proposal’s deadline before arming the timer. Skip the attempt if the parent’s deadline exceeds that budget. |
| Low | `docs/spec/execution.md:168`, `crates/node/README.md:9` | BP1 omits the overflow outcomes and the timestamp floor after a backward clock step. | `propose.rs:12–16` checks both additions and returns `max(now, parent + 50)`. | Document both `None` cases, the floor, and the agreed timeout behavior. |

Every returned timestamp meets BV1’s spacing check. The helper’s arithmetic is checked or saturating, and I found no input-driven panic in the inspected runtime paths. `proposal_timestamp` is sound for the pinned deterministic runner’s normal ahead, behind, and integer-overflow cases. Platform-specific `SystemTime` overflow and test execution are **unverified**. The read-only filesystem blocked the build.

**BP3 matches decision 0038, the execution spec, README, and STATUS.** `build` allows transactions at K and empties the pool at K+1, then certifies either result. Marshal dispatches finalized blocks in order. Each successful delivery advances `applied`, so BP3 permits eligible transactions again once the gap falls to K. The restart test rebuilds the parent from ancestry and checks K+1 again. PR 6 carries the sim check and T5 pool bound.

**Missing tests**

- BP1: far-future representable parent with a bounded proposal attempt, plus a backward clock step during the wait.
- BP3: commit one ancestor and show the same candidate height accepts a transaction again.
- PR 6 sim: require a proposal beyond K during the stall and a non-empty proposal after catch-up, so the check cannot pass vacuously.
### Responses

| # | Severity | Finding | Verified? | Action | Rules |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | BP1 can wait decades for a far-future parent, and return early past Tokio's 30-year cap | **True, but bounded by Commonware.** A far-future parent needs a quorum whose clocks accepted it, since BV2 keeps a verifier pending past 1 s ahead. The wait runs inside the proposal, which marshal cancels when Simplex drops the receiver at the leader timeout (`marshal/application/build.rs:225–249` at the pin, as Codex cites). Even a time returned early is the parent's plus 50 ms, so BV1 accepts it and BV2 keeps verifiers pending. | **No change (process rules 1 and 2):** Commonware's cancellation is the bound, and a separate budget would add a rule. PR 6's carried requirements state that `timestamp` runs inside the proposal. **For the owner** if a budget is wanted anyway. | None. |
| 2 | Low | BP1's docs omit the `None` cases and the floor | Yes. | The node README states both `None` cases, the floor after a backward clock step, and the bound by consensus. The spec keeps BP1's one-line rule (process rule 6). | None. |

Missing tests:
- **BP3 refills once an ancestor commits:** added to `empty_past_k` (deliver block 1; the same height K + 1 then includes the transfer).
- **The PR 6 sim must exercise BP3 non-vacuously:** added to PR 6's carried requirements.
- **BP1 with a bounded attempt and a backward clock step during the wait:** not added. The deterministic runtime's clock only moves forward. The bounded attempt is PR 6's (marshal's cancellation), and the step back is AP4's `m1_committee_clock_jump`.

Round 1 has no High, and its Medium is answered with evidence and no behaviour change, so there is no round 2 (the owner's process rules). The Medium is left to the owner.
