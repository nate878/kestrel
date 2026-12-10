# Codex findings: S1 PR 5a (#20), simulation harness and safety scenarios

Reviewer: Codex, diff mode, ran the tests. Prompt: `prompts/reviews/s1-pr5a-sim-harness-codex.md`. Saved verbatim below.

---

**Verdict — reject.** The tests pass, but the shared harness can miss violations of the finality and vote-release rules it claims to check.

Reviewed `c0ae28f` against `main` at `eaaa181`. On pinned Rust 1.100.1, `cargo test -p kestrel-sim` passed 19 tests, and `cargo test -p kestrel-sim -- --ignored` passed the full 160-case twins campaign in 140 seconds. All four crypto cleanup tests passed. GitHub reports five successful CI jobs. The working tree is clean. [PR #20 checks](https://github.com/nate878/kestrel/pull/20/checks)

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [sim/src/harness.rs:219](/workspace/kestrel/sim/src/harness.rs:219), M3 | The finality check can miss forks across views. | `parent >= low` compares view numbers. A later finalization can satisfy it through a higher-view parent on another branch. The mock reporter also retains only the first finalization per view. | Record every finalization event and follow mock parent digests to check that all finalized blocks lie on one chain. |
| High | [sim/src/ledger.rs:69](/workspace/kestrel/sim/src/ledger.rs:69), D4 and B3 | The ledger misses releases to the reporter and some releases to the batcher. | CW replay reports own votes without using the network. Live publication hands votes to the batcher before the sender’s quota check can suppress the callback. A locally assembled certificate can carry such an attestation to peers. | Observe local votes at the voter’s batcher handoff and replay reporting boundary. Check B3 at release. |
| Medium | [sim/src/node.rs:91](/workspace/kestrel/sim/src/node.rs:91) | `kill` does not guarantee that a node has stopped before restart. | Abort requests cancellation before the actors drop their handles. Block writes spawn under a sibling context and can outlive both aborted tasks. CW’s memory backend keeps unsynced writes in the open blob, so reopening sees the durable image. | Put certification work under the node’s task scope, wait for teardown before restore or reopen, and describe the simulator’s durability semantics accurately. |
| Medium | [sim/src/scenarios/t13_replay.rs:82](/workspace/kestrel/sim/src/scenarios/t13_replay.rs:82), R1–R3 | T13 accepts any engine exit as proof of the replay conflict. The shared check also omits unexpected stops. | CW’s engine returns when any actor ends. The focused rerun showed the expected Patch 4 panic in both orders for both vote kinds, but the test discards the exit cause. | Assert the specific voter panic and check that expected-live engines remain running at scenario end. |
| Medium | [sim/src/scenarios/v10_equivocation.rs:104](/workspace/kestrel/sim/src/scenarios/v10_equivocation.rs:104), V10 | Blocking and an empty fault map leave the evidence assertion incomplete. | CW can block during validation, and its mock reporter filters invalid evidence into `invalid_votes`. T1 also omits upstream’s `assert_no_invalid`. | Assert the comparison outcome and raw evidence count in V10. Restore the invalid-activity assertion in T1. |

CW syncs the journal before live publication. The watched channel covers normal network sends, including nullify retries and sends after restart. The resolver and certificate channels carry certificates, and the reporter reruns V5 on reported certificates. The B3 unit test trips before sync and passes after it. T13 exercises both vote kinds at view 5 and below it at view 4, with later voting as the positive control.

T12’s durable journal copy models AR3’s journal-only rollback. Disabling skip is appropriate for keeping the scripted view open, and the run requires both X’s conflict and peer attribution. T14 constructs the five claimed inputs, and CW blocks on decode or verification failure before forwarding to the voter. T1 preserves CW’s post-prefix progress and twin-only attribution checks, with a real resolver for honest nodes and twin weight below one-third. T2 checks both offline stake extremes.

The O2 override keeps debug assertions and overflow checks. The cleanup tests check types, and the crypto spec records an earlier O2 wipe audit. Constant-time behavior under this profile and Miri are **unverified**. The current node crate has no dependency edge to Commonware. A future node sharing that dependency can receive `mocks` during workspace tests. The mock limits B3 to digest durability, leaves B1–B2 uncovered, and checks O-C6 in the harness.

**Missing tests**

- Same decoded subject with different bytes in the D4 ledger. The existing unit test covers all three conflict rows, notarize plus nullify, and byte-identical retries.
- Two independently verified signatures for one V10 subject before compaction, using a test-only fixture.
- Restart during certification with a check for stale writes or votes.

**Anything to simplify**

- Generate V10 mutations by name from the actual vote. The separate probe can change which cases run.

---

## Round 2

Reviewer: Codex, diff mode, ran the tests (serially and in parallel). Prompt: `prompts/reviews/s1-pr5a-sim-harness-codex-rereview.md`. Saved verbatim below.

**Reject.** On PR #20 at `647a8ec` against `main` at `eaaa181`, the requested `cargo test -p kestrel-sim --locked` failed three T13 tests. The new process-wide panic hook mixed panics from concurrent tests. The checkout is clean.

### Round 1 findings

1. **M3 — closed for the reported gap.** The tap retains every honest finalization report, and the parent-digest walk rejects both the cross-view fork and unknown ancestry. The configured floor has a separate edge case below. [finality.rs](/workspace/kestrel/sim/src/finality.rs:20)
2. **D4 and B3 — partially closed.** Both new observation tests pass. The batcher tap runs when it accepts a vote, after the voter enqueues it. If the network send is suppressed, a block sync between enqueue and acceptance can hide an early finalize handoff. Mailbox overflow can also prune or coalesce votes before they reach the tap. Check B3 at enqueue. [ledger.rs](/workspace/kestrel/sim/src/ledger.rs:243) · [batcher ingress](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/batcher/ingress.rs:133)
3. **Kill — closed.** Commonware’s supervision cancels the node’s application, engine, and block writes. The join and additional deterministic tick drain cancellation before restart. The stale-write regression passes, and the README accurately describes storage durability. [harness.rs](/workspace/kestrel/sim/src/harness.rs:141)
4. **T13 and unexpected stops — partially closed.** Expected-live checks are in place. The exact Patch 4 panic and floor cases pass serially. Parallel panic attribution fails on both revisions. [t13_replay.rs](/workspace/kestrel/sim/src/scenarios/t13_replay.rs:112)
5. **V10 and T1 — partially closed.** All four inputs pass the validity and zero-raw-evidence assertions, and T1 checks invalid activity. The `"invalid signature"` warning also comes from batch verification, so the text alone cannot identify the comparison branch. Assert the warning’s source site. [V10 assertion](/workspace/kestrel/sim/src/scenarios/v10_equivocation.rs:161) · [batch verifier](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/batcher/actor.rs:361)

### New findings

| Severity | Location | Issue | Smallest fix |
|---|---|---|---|
| Medium | [capture.rs:19](/workspace/kestrel/sim/src/capture.rs:19) | T13 captures panics from unrelated test threads. | Install one hook with a scoped thread-local panic buffer. |
| Low | [finality.rs:49](/workspace/kestrel/sim/src/finality.rs:49) | The configured floor digest can be reported at another view and still pass. | Bind each root digest to its configured view. |

**Verification.** On Rust 1.100.1, `eec765a` failed exactly as stated: the fork and unknown ancestry slipped through, both vote observations were missed, and a write survived kill. All five regressions passed at `c5cfb8c`, which passed **27 tests serially** and failed the same **three T13 tests in parallel** as the PR head. The full **160-case twins campaign passed** in 176 seconds. The vendor check confirmed Commonware `2a4fd93` plus both patches.

The hedged fixture leaves existing signing paths intact. Default release rejects it. Release with debug assertions accepts it, and feature unification can expose it in a joint debug build once the node shares the dependency. The current node has no such dependency.
