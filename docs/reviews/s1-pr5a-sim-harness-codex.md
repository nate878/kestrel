# Codex review: S1 PR 5a, simulation harness and safety scenarios (diff mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff

**What this change is meant to do:** S1 pull request 5a, the first of three for the simulation suite (consensus spec "Test plan"). It builds the `kestrel-sim` harness and the safety scenarios T1, T2, T12, T13, T14 and V10. PR 5b adds T3–T6 and T17 with the L3 recovery checks; PR 5c adds T7–T11 and the measurements. No production code changes.
- **Harness.** Every node is CW's real Simplex engine from `vendor/commonware-consensus` (Patches 3 and 4) over Kestrel's `Scheme`, with CW's mock application and reporter (`mocks` feature), on CW's deterministic runtime and `p2p::simulated` with the spec's "home" link profile. The crate is `#![cfg(test)]` and has only dev-dependencies.
- **Checks every scenario ends with** (`harness::check_run`): one finalized block per view and no finalized view skipped; every certificate a node accepted passes V5 (the mock reporter re-verifies with the scheme); no honest D4 conflict, judged on each honest node's vote channel as the vote leaves (`ledger.rs`, through the simulated network's `split_with` forwarder); no finalize vote released before its block was synced to the node's block store (B3; the application's certification writes and syncs the block first).
- **Scenarios:** T1 ports CW's twins campaign; T2 skewed stakes with the f heaviest or lightest offline; T12 journal rollback double-vote; T13 planted conflicting own votes, above, at and below the replay floor; T14 five forged certificates from non-members; V10 one subject with changed signature bytes through the batcher.
- **Build:** root `Cargo.toml` builds dependencies and `kestrel-crypto` at opt-level 2 in dev and test profiles. CI's Windows job excludes `kestrel-sim`; the nightly `long-simulation` job runs `#[ignore]`d long scenarios.

Check especially:
- **The harness checks are sound and cannot pass vacuously.** Does the ledger see every vote an honest node releases to the network, including retries and votes sent after a restart? Is judging at the vote channel equivalent to the signer spec's "released" for D4 here? Is the B3 check made at the instant CW releases a finalize (after its journal sync), and could a finalize reach peers by any other path (the batcher, the resolver, the certificate channel) without passing it? Do `ledger_flags_exactly_d4` and `ledger_flags_finalize_before_sync` cover every D4 row and both "never" cases?
- **Kill -9 semantics.** `Node::kill` aborts the engine and application tasks; storage keeps unsynced writes, as a killed process's page cache does. T12 restores the journal from `logical_blob`, the *durable* contents. Is this a faithful "copy of the data directory"? Could aborting leave a journal handle open, or let a stale task act after restart?
- **T13.** The scenario runs with `catch_panics = true` so one member's replay panic ends only that member; the production setting is false (M1 follow-up). Does "engine handle completed" really mean the voter panicked, given that the controls run and that the first planted vote is replay-reported before the stop? Do the at/below-floor cases prove R3 (both notarize and finalize pairs, views 5 and 4, floor 5)?
- **T12** is non-vacuous: it fails unless X releases a conflicting notarize at v and a peer reports `ConflictingNotarize` naming X. The skip policy is disabled there because a silent leader is treated as inactive at once (CW `batcher/actor.rs:214-235`). Is that acceptable, or does it hide something T12 should exercise?
- **T14.** Every member must block each of five injectors, and none may report the forged view. Are the forgeries what the spec names (weight Q − 1, wrong bitmap length, extra signatures, one bad signature)? Is "blocked by every member" the right proof of "rejected before voting on it"?
- **V10.** The changed bytes are invalid encodings (S + L, hint padding, a flipped bit). A second *valid* signature over one subject (hedged ML-DSA) is not tested, because `kestrel-crypto` exposes no hedged vote signer. At certified views CW's batcher compacts votes and drops a later same-signer vote silently. Is the scenario's view choice sound, and is the missing valid-signature case a real gap?
- **T1.** Honest members get a real resolver channel; CW's twins tests use an inert one and predate Patch 3. The twins hold f seats under the cap, which the scenario asserts is under one-third of the weight. Are the safety, liveness and attribution checks equivalent to CW's?
- **Build profile.** Is optimizing `kestrel-crypto` in dev and test builds safe for its own tests (zeroize, constant-time and Miri checks)? Could the `mocks` feature reach a node build through feature unification when the whole workspace is tested?
- **Deviations from the spec**, which the pull request lists: the mock application (digest payloads, no coded blocks), so B1 and B2 are not simulated; `engine_config_is_pinned` checks the harness's configuration, since the node crate does not exist yet.

**Attached:**
- `CLAUDE.md`, `sim/README.md`
- the spec pages this touches: `docs/spec/consensus.md` "Test plan" (T1, T2, T12–T14, "Checked in every scenario"), V5, V7, V10, R1–R3, B3, O-C6; `docs/spec/signer.md` D4 and AR3
- the diff, from `git diff main...HEAD`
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
