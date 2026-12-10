# Codex findings: S1 PR 4 (#19), Patch 4 stop on conflicting own votes at replay

Reviewer: Codex, diff mode, ran the tests. Prompt: `prompts/reviews/s1-pr4-patch4-codex.md`. Saved verbatim below.

---

## Verdict

**Approve with fixes.** Reviewed PR #19 at `eec228f` against `main` at `6c59a7b`. The voter implements R1–R3. The Kestrel checkout is clean.

- `cargo test -p kestrel-consensus` passed with 40 tests and one ignored.
- `scripts/vendor-check.sh` passed. The published crate plus both patches matches the vendored tree byte for byte, and Cargo resolves to that tree.
- `scripts/vendor-upstream-tests.sh` passed in a temporary checkout of pinned Commonware. All 1,337 selected tests passed, including the four new replay tests. The upstream profile skipped 310, with zero patch exceptions.
- GitHub CI passed the vendor, upstream, Linux, and Windows jobs. The Windows job excludes `kestrel-consensus`, which runs under WSL2 for Windows validators. [PR checks](https://github.com/nate878/kestrel/pull/19/checks)

## Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | [Consensus spec, failure handling](/workspace/kestrel/docs/spec/consensus.md:387) and [security argument](/workspace/kestrel/docs/spec/consensus.md:408) | The summaries overstate replay coverage and what the panic prevents. | R3 applies above the configured floor. The actor can report the first vote before reaching the conflict at `actor.rs:1133–1165`. | Qualify the failure row with “above the configured replay floor.” Say the panic prevents entry into live voting and that earlier replay reports may already have occurred. |
| Low | [Consensus crate README](/workspace/kestrel/crates/consensus/README.md:3) | The ownership summary omits Patch 4. | The crate’s `CLAUDE.md` and the vendor patch README list it. | Add the replay corruption check to the ownership summary. |
| Unverified | R1 / signer J4 | Production `catch_panics` is unverified. | Pinned Commonware defaults to `false`, forwards the voter panic to the Tokio runner, and resumes unwinding after cleanup. Kestrel’s node crate is still a stub. | Verify the setting and assert process exit when the node runtime is wired. [Commonware runner](https://github.com/commonwarexyz/monorepo/blob/2a4fd93e2253748188ebcb17fe6ce9e4d7eff7bc/runtime/src/tokio/runtime.rs#L480-L507) |

**Replay and signing.** Every decoded artifact above the fixed floor goes through `State::replay` and its per-view `Round::replay`. After initialization, only replay accesses the two new fields. `Proposal` equality includes epoch/view, parent, and payload. Within one epoch/view, a different parent or payload is a D4 conflict. Attestation bytes are outside the comparison. The patch header and vendor patch README accurately describe this scope. [Replay loop](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1113) · [Round lookup](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/voter/state.rs:881) · [Proposal](/workspace/kestrel/vendor/commonware-consensus/src/simplex/types.rs:709)

**Legitimate journals.** A crash before append leaves no journaled or released vote. A surviving append restores its guard before voting resumes, and live publication follows sync. `broadcast_notarize` and `Decision::Finalize` block a second vote of their respective kinds. Certificate replacement in the `restart_equivocation_*` cases can change the slot while those guards stay set. Twins use separate partitions. Handoff proposals use the same notarize constructor, and the same-term gate adds checks before the same finalize constructor. Patch 4 adds no journal writes, network queues, or timeouts. [Append and sync](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:322) · [Vote guards](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/voter/round.rs:754) · [Finalize gate](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/voter/state.rs:765) · [Twins partitions](/workspace/kestrel/vendor/commonware-consensus/src/simplex/mod.rs:8859)

## Missing tests

- **R2:** The positive test puts notarization before own finalize in both sequences. Put both own votes first in one sequence and both certificates first in the other. The conflict tests already check both orders and exact messages, and the duplicate test covers both vote kinds together. [Replay tests](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/voter/round.rs:2178)
- **R3:** Extend PR 5’s T13 with cases exactly at and below the configured floor. Assert startup completes and those votes produce no replay reports. Use the existing voter restart test as a reference. [Floor test](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/voter/mod.rs:881)

## Anything to simplify

Keep each assertion beside its signer check in the corresponding replay arm.
