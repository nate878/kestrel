# kestrel-sim

Owns the single deterministic simulation suite (consensus spec "Test plan", T1–T17), built on Commonware's deterministic runtime and simulated network.

**Spec:** `docs/spec/consensus.md` ("Test plan"). Each scenario cites the rules it checks.

## What runs

Every node is Commonware's real Simplex engine from `vendor/commonware-consensus` (voter, batcher and resolver, with Patches 3, 4 and 5) over Kestrel's `Scheme` (Patches 1 and 2). The application and reporter are Commonware's mocks: payloads are digests carried by an in-memory relay, not coded blocks (see Limits). The leader configuration is O-C6's (`engine_config_is_pinned`).

The crate is test-only: `lib.rs` is `#![cfg(test)]` and every dependency is a dev-dependency, so the suite adds no crate and no feature to a node build. It enables two test-only features: Commonware's `mocks`, which in debug builds also brings Patch 5's hooks (inert outside `kestrel_test::capture`, logs capped); and `kestrel-consensus`'s `test-hedged-vote` (V10's second valid signature), which a release build refuses to compile.

## Layout

- `committee.rs`: deterministic composite keys, admitted committees and each member's `Scheme`.
- `network.rs`: the simulated network, its three channels and the "home" link profile (NA/EU regions, 20–40 ms within and 45–60 ms across, 10 ms jitter, 50 Mbps up and 300 Mbps down).
- `node.rs`: one validator. Everything it runs (engine, application, block writes) is a descendant of one task, so a kill stops all of it. Certification succeeds only after the block is written and synced to the node's block store (B3's application side); the ledger marks a write only once it starts, and Patch 5's crash points (H5) can halt the store before the write, after it and after the sync. `Refusal` makes every node's application refuse certification from a view on (the L3 check by nullification).
- `filter.rs`: test filters on what a node receives, set and lifted during a run: drop every certificate-channel message, or every vote a rule picks (by sender and decoded vote). Dropped messages are discarded on arrival.
- `l3.rs`: the L3 recovery checks. Runs a scenario inside Patch 5's capture with L3 on or off, reads Patch 5's ordered trace (H2) and the node's `kestrel_l3_recovered_total`, and compares the two runs. `exit` finds the node's first transition out of its first stalled view and credits it to a counted reply only if the voter was applying that reply's message when it moved, in the same incarnation (`l3_tests.rs`). `settle` watches for 30 s from the first stall. `hold` keeps a node in one view; `release_behind` lets votes through once the rest are past it + 3.
- `observer.rs`: the ledger's two taps on each node: its reporter (CW's mock reporter, shown every activity first) and its vote sender (each vote judged as the voter sends it, before the network's rate limit).
- `ledger.rs`: judges each own vote of each node as it is released: D4 conflicts by signer and view slot, and finalize votes released before their block was synced (B3). Own votes are observed at three places: the vote sender, which CW's voter calls right after enqueuing the vote to its batcher with no await between, so the vote is judged at enqueue, before any rate limit, mailbox overflow or block sync; CW's batcher reporting each vote it accepts, own votes included; and replay's reports of restored own votes. It also records every finalization report, every block's parent (from the mock contents the relay carries) and every raw evidence report.
- `finality.rs`: M3 over every finalization report: all finalized blocks lie on the highest one's ancestry, followed by parent digest down to genesis or the configured floor; a root reported at a view other than its own fails.
- `harness.rs`: `Sim` (network, nodes, kill and restart, journal snapshot and restore) and `check_run`, the checks every scenario ends with: every node still held is running; no invalid vote or certificate reported (CW's `assert_no_invalid`, V4 and V5); M3; no honest D4 conflict; no early finalize.
- `capture.rs`: panics (file and message), recorded per thread under one process-wide hook, and the peer blocks CW logs with their reasons and source sites.
- `forge.rs`: proposals, votes and certificates signed as any member, and artifacts planted in a member's voter journal.
- `scenarios/`: one file per spec test.

## Scenarios

| Test | File | Checks |
| --- | --- | --- |
| baseline | `healthy.rs` | n = 7, home profile, 50 views |
| T1 | `t01_twins.rs` | CW's twins cases at n = 4 and 7, equal and skewed weights; 4 sampled cases each in PR CI, the full campaign nightly (`--run-ignored only`) |
| T2 | `t02_skewed.rs` | the f heaviest, then the f lightest, offline at n = 7 and 13; every finalization weighs at least Q |
| T3 | `t03_cut.rs` | the f heaviest cut off 60 s (the rest finalize; the cut ones come back through L3), then f + 1 (after a 2 s grace period no node reports a new finalization; progress resumes); L3 checks by finalization and by nullification on a member held in view 12 |
| T4 | `t04_selective.rs` | n = 4: a Byzantine member sends its votes for the views it leads to two honest members only; over views 5–104 both recipients report each such view's notarization and finalization, and the third never notarizes it, leaves it and votes again; L3 check by finalization when it withholds everything |
| T5 | `t05_late_join.rs` | a member starts 30 s late (5 minutes nightly), catches up and finalizes; the same run is its L3 check by finalization |
| T6 | `t06_kill.rs` | a random member killed every 10–60 s at each of Patch 5's crash points in turn (before and after a block write, after its sync, before and after a journal sync) and restarted from storage, for 3 minutes (30 nightly); the rest finalize while it is down, each restart votes again, a kill lands mid-write, every finalized block is on disk at over W/3; L3 checks by finalization and by nullification on a restarted member |
| T12 | `t12_rollback.rs` | a journal restored from a copy double-votes; peers report D4 evidence |
| T13 | `t13_replay.rs` | conflicting own votes stop the member at replay; at and below the replay floor they are skipped and never reported |
| T14 | `t14_acceptance.rs` | five forged certificates are rejected by every member |
| T17 | `t17_long_stall.rs` | finalize votes dropped after minute 1 for 3 minutes (30 nightly) while one member is cut off 10 s in every 30: its resolver holds at most one stalled-ask subscriber open at every sample (Patch 5, H4), its stalled views rise, every cut brings a fresh stall that it leaves, and counted replies cause its exits by notarization and by nullification; after the filter lifts, finalization resumes and its open stalled asks fall to zero |
| V10 | `v10_equivocation.rs` | one subject with changed signature bytes (three invalid re-encodings, and a second valid hedged signature) gives no evidence report through CW's batcher, and every member blocks at the same-subject comparison (checked by its source line) |
| harness | `harness_selftest.rs`, unit tests in `ledger.rs` and `finality.rs` | each check trips: a cross-view fork, unknown ancestry, each D4 row, B3, own votes seen at the batcher and at replay with the sender unwatched, a vote judged though the rate limit refuses it, a floor reported at another view, and a kill during a block write |

## Invariants

- Every run is reproducible from its seed.
- A panic in any node fails the run, as `catch_panics = false` stops a node; only T13 catches one member's replay panic to watch the rest continue, and asserts it is Patch 4's.
- A node the scenario still runs at the end must not have stopped.

## Kill and storage

`Sim::kill` aborts the node's task, which aborts every task under it, then waits until that task has ended and one more tick has passed: the deterministic runtime polls every aborted task before it advances the clock, so no task of the old node is left to write or vote. Restoring a journal or restarting the node comes after that.

CW's deterministic storage keeps only synced bytes durable: each open copies the blob's synced contents, writes stay in that handle until it syncs, and a blob has one open at a time. So a kill here loses every unsynced write, as a power cut does. A real kill -9 is milder: the OS keeps the process's unsynced writes in its page cache. The rules checked here hold under the stricter model; a scenario that needs unsynced writes to survive would need another model. `Sim::snapshot_journal` copies the synced contents, which is what a copy of the data directory holds once the node has synced.
- Long runs happen in the nightly workflow, not by hand.

## Limits

- Blocks are digests, not coded blocks: marshal's coded dissemination and reconstruction (B1, B2) are not simulated. B3 is checked at each finalize release against the node's synced block store.
- Without marshal, T5 does not exercise B4's block sync, and T6 does not run B2's shard-holder kills; both come with PR 5c's coded blocks.
- The mock application is used for the safety tests only. The measurements (T10, T11) use Commonware's real coded block spreading with realistically sized dummy payloads (owner decision).
