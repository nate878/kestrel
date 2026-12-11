# kestrel-sim

Owns the single deterministic simulation suite (consensus spec "Test plan", T1–T17), built on Commonware's deterministic runtime and simulated network.

**Spec:** `docs/spec/consensus.md` ("Test plan"). Each scenario cites the rules it checks.

## What runs

Every node is Commonware's real Simplex engine from `vendor/commonware-consensus` (voter, batcher and resolver, with Patches 3, 4 and 5) over Kestrel's `Scheme` (Patches 1 and 2). In the safety scenarios the application and reporter are Commonware's mocks: payloads are digests carried by an in-memory relay. The coded runs (`coded/`, PR 5c) instead run Commonware's real coding marshal under the same engine: CW's `Marshaled` around a dummy-payload application, CW's marshal actor with its p2p resolver, and CW's shard engine (B1–B4). The leader configuration is O-C6's (`engine_config_is_pinned`).

The crate is test-only: `lib.rs` is `#![cfg(test)]` and every dependency is a dev-dependency, so the suite adds no crate and no feature to a node build. It enables two test-only features: Commonware's `mocks`, which in debug builds also brings Patch 5's hooks (inert outside `kestrel_test::capture`, logs capped); and `kestrel-consensus`'s `test-hedged-vote` (V10's second valid signature), which a release build refuses to compile.

## Layout

- `committee.rs`: deterministic composite keys, admitted committees and each member's `Scheme`.
- `network.rs`: the simulated network, its channels (three for Simplex, two more for the coded runs' marshal) and the "home" link profile (NA/EU regions, 20–40 ms within and 45–60 ms across, 10 ms jitter, 50 Mbps up and 300 Mbps down), and T8's lossy variant (5% loss, 100–200 ms extra jitter per link).
- `node.rs`: one validator. Everything it runs (engine, application, block writes) is a descendant of one task, so a kill stops all of it. Certification succeeds only after the block is written and synced to the node's block store (B3's application side); the ledger marks a write only once it starts, and Patch 5's crash points (H5) can halt the store before the write, after it and after the sync. `Refusal` makes every node's application refuse certification from a view on (the L3 check by nullification).
- `filter.rs`: test filters on what a node receives, set and lifted during a run: drop every certificate-channel message, or every vote a rule picks (by sender and decoded vote). Dropped messages are discarded on arrival.
- `l3.rs`: the L3 recovery checks. Runs a scenario inside Patch 5's capture with L3 on or off, reads Patch 5's ordered trace (H2) and the node's `kestrel_l3_recovered_total`, and compares the two runs. `exit` finds the node's first transition out of its first stalled view and credits it to a counted reply only if the voter was applying that reply's message when it moved, in the same incarnation (`l3_tests.rs`). `settle` watches for 30 s from the first stall. `hold` keeps a node in one view; `release_behind` lets votes through once the rest are past it + 3.
- `observer.rs`: the ledger's two taps on each node: its reporter (CW's mock reporter, shown every activity first) and its vote sender (each vote judged as the voter sends it, before the network's rate limit).
- `ledger.rs`: judges each own vote of each node as it is released: D4 conflicts by signer and view slot, and finalize votes released before their block was synced (B3). Own votes are observed at three places: the vote sender, which CW's voter calls right after enqueuing the vote to its batcher with no await between, so the vote is judged at enqueue, before any rate limit, mailbox overflow or block sync; CW's batcher reporting each vote it accepts, own votes included; and replay's reports of restored own votes. It also records every finalization report, every block's parent (from the mock contents the relay carries) and every raw evidence report.
- `finality.rs`: M3 over every finalization report: all finalized blocks lie on the highest one's ancestry, followed by parent digest down to genesis or the configured floor; a root reported at a view other than its own fails.
- `harness.rs`: `Sim` (network, nodes, kill and restart, journal snapshot and restore) and `check_run`, the checks every scenario ends with: every node still held is running; no invalid vote or certificate reported (CW's `assert_no_invalid`, V4 and V5); M3; no honest D4 conflict; no early finalize.
- `coded/`: the coded runs. `block.rs` is the dummy block: a header plus `payments` zero-filled payments of `payment_bytes` each, at most 300 per block: 2,600 bytes for a plain transfer whose sender's keys are in state, 3,950 when it carries the keys (design: an account's first outgoing transaction, about 1.35 KB extra). `app.rs` builds blocks no sooner than 250 ms (loaded) or 2 s (idle) after their parent, carrying every payment that arrived since (300 payments/s, evenly spaced); its verify checks the payment count chain; it executes nothing. `node.rs` wires Simplex, `Marshaled`, the marshal actor, its resolver and the shard engine as CW's coding harness does, on five channels (vote, certificate, resolver, backfill, shards). `store.rs` opens marshal's archives. `gate.rs` filters what a coded node sends: its shard relays (CW's sends to all on the shard channel; dispersal goes one recipient at a time) and its backfill channel, kept across restarts. `run.rs` is `Coded` (network, nodes, kill and restart from storage, `check`) and the T10/T11 report.
- `meter.rs`: measurements from outside the engine: bytes each node hands to the network per channel (message bytes times accepted recipients, counted at its senders), when each block was built, when each node reported its finalization, and when marshal delivered it to the node's application. Nearest-rank percentiles.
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
| T8, T10, T11 | `t10_t11_measure.rs` | coded stack at n = 7 and 13: loaded healthy, idle healthy, loaded on T8's lossy links, loaded with f members cut for the middle third and reconnected; also loaded with every payment carrying its sender's keys, and loaded with one validator powered off with CW's leader-skip policy on and off (n = 7 in PR CI). 20 s windows in PR CI, 5 minutes nightly, where loss-only and jitter-only runs split T8's cost. The bars apply to the healthy 2.6 KB runs. Healthy runs fail on the design's bars (finality p50 ≤ 350 ms and p99 ≤ 1 s; upload ≤ 25 Mbps; no certificate-channel bytes). Every run ends with the scenario checks and must finalize; cut members must catch up. Prints block finality, marshal delivery, the payment-in-wallet proxy and upload by channel |
| T5, T6 (coded) | `coded_recovery.rs` | T5's B4: a member starts 30 s late (5 minutes nightly) and receives every block finalized before it joined through marshal's backfill, then finalizes new blocks and votes. T6's B2 run: no member relays its shard or serves whole blocks, and the first block built after that is notarized; its leader is killed; every other member nullifies that view, none certifies it, and it is never finalized; with relays and the leader back, the chain moves on. Red check: without the drops the view is not nullified |
| T9 | `t09_flooded.rs` | n = 7 loaded: one member limited to 5 Mbps each way, a Byzantine member (running no node) floods its shard channel with 16 KB of junk every 10 ms for 30 s; the chain continues, gaps between the other members' finalizations stay within the certification timeout plus 1 s, the slow member keeps voting. The same run without the flood is the control |
| coded | `coded_smoke.rs` | n = 4, the coded stack finalizes loaded blocks and passes the scenario checks |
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

- In the safety scenarios blocks are digests, not coded blocks. B3 is checked there at each finalize release against the node's synced block store. In the coded runs, blocks are stored by CW's marshal, and `Marshaled` answers verify and certify only after marshal reports the block durable; the ledger's per-release B3 check does not apply to them.
- T6's B2 run models the honest shard holders dying before they relay by dropping their relays and their whole-block service, and kills only the leader (the one member with the whole block); the members stay up to nullify.
- T7 (three epochs on the coded stack) is not here: it needs something that starts each epoch's engine and hands marshal over at the boundary, which neither the sim nor the pinned crates provide.
- The simulation charges no CPU time: signing, verifying, coding and disk cost nothing, so finality figures are lower bounds. Byte counts are message bytes; real links add encryption and TCP/IP framing.
- T10's comparison with unpatched CW broadcasts is not run: the build has one vendored Commonware.
- The mock application is used for the safety tests only. The measurements (T10, T11) use Commonware's real coded block spreading with realistically sized dummy payloads (owner decision).
