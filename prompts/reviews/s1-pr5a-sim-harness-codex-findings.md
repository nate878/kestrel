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
