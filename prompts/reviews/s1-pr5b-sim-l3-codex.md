# Codex review: S1 PR 5b, L3 recovery scenarios and the test-only L3 switch (diff mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff

**What this change is meant to do:** S1 pull request 5b, the second of three for the simulation suite (consensus spec "Test plan"). It adds T3–T6 and T17 with the L3 recovery checks, on PR 5a's harness. PR 5c adds T7–T11 and the measurements.
- **Patch 5** (`vendor/commonware-consensus.patches/0005-test-only-l3-hooks.patch`, spec H1–H3; a new diff against Commonware, so F3 applies). Compiled only under `cfg(all(feature = "mocks", debug_assertions))`, Patch 3's resolver logs each stalled-view report it receives (signer, view) and each certificate it counts in `kestrel_l3_recovered_total` (signer, stalled view, bytes). Inside `kestrel_test::with_l3_off` it ignores stalled-view reports after logging them. The logs and switch are thread-local. No new feature: only `kestrel-sim` enables `mocks`, as a dev-dependency, and release builds lack the hooks. (A first version used a new feature with `compile_error!` in release; CI's upstream suite failed on `unexpected_cfgs` because Commonware's workspace does not declare it.) Red first: the L3-off runs failed ("with L3 off, it left view 12") until the `return` was wired.
- **Harness additions:** `filter.rs` (per-node inbound filters: drop every certificate-channel message, or votes a rule picks by sender and decoded vote); `node::Refusal` (every node's application answers `false` to certification from a view on); `l3.rs` (the shared check: run with L3 on and off on one seed, read the logs and the node's counter, correlate each counted reply with the first certificate the node's voter reported that moves it out of the stalled view, byte for byte; `hold`, `release_behind`, `settle`); `network::Home::{cut, heal}`; `Sim::{voted_view, wait}`; `Ledger::{certificates_of, notarized}`.
- **Scenarios:** T3 (f heaviest cut 60 s, then f + 1; L3 checks on a member held in view 12, by finalization and by nullification); T4 (n = 4, a Byzantine member withholds its votes for the views it leads from one honest member over 100 views; L3 check when it withholds everything from a view it leads); T5 (late join, 30 s in PR CI and 5 minutes nightly; the run is its own L3 check); T6 (random kill and restart every 10–60 s for 3 minutes, 30 nightly; L3 checks on a restarted member, the nullification one held in view 12 first); T17 (finalize votes dropped at every member after minute 1, one member cut 10 s in every 30, 3 minutes, 30 nightly).

Check especially:
- **Patch 5 cannot reach a node.** Is gating on `mocks` plus `debug_assertions`, with dev-dependency-only use, enough? With `mocks` unified into a joint debug build (Cargo feature unification once the node depends on Commonware), what changes for a node that never calls `with_l3_off`: the logs grow without bound. Is the STATUS M1 item (CI check that node builds contain no test-only switch) the right place for that? Is gating in the resolver's `stalled` (after logging, before any state change) equivalent to "L3 disabled": no stalled ask is made, while the rest of Patch 3 is unchanged?
- **Only L3 can restore the node.** For each variant, could the lagging node leave its view by another path: L2 entry certificates (certificate channel dropped), live votes (held, then peers past v + 3), the resolver's background scan or ancestry fetches, a nullify retry, a restart's replay? The L3-off runs say no for 30 s of simulated time. Is that window long enough to stand for "never"?
- **The correlation is the right one.** `l3::left_by` takes the first certificate the voter reported (`Activity::Nullification`, `Finalization`, or `Certification` of a notarization) at or above the stalled view. Is that the certificate it actually used to leave the view, given that the voter reports after journaling and a notarization moves it only once certified? Could a counted reply that arrived after the voter left be matched wrongly, or a correct one rejected?
- **The nullification variant.** Certification refused (`false`) from v on, at every node, until the lagging node has voted past v. Does that guarantee peers can answer `produce(v)` only with v's nullification? Is answering `false` a faithful reading of "withholds certification"?
- **T3's f + 1 check** samples "no finalization" from 2 s after the cut. **T4** asserts the honest member never notarized a view the Byzantine member leads, and votes again within the next four views. **T6** asserts a kill landed mid-write, each restart votes above its pre-kill view, the rest finalized while it was down, and every finalized block is synced at members over W/3. **T17** samples the cut member's CW resolver gauges `fetch_pending` + `fetch_active` each second and requires at most 1, which covers "at most one stalled ask open and a bounded fetch set" because a stalled ask is a fetch. Are these non-vacuous and sufficient? Is that gauge sum the right count of open asks?
- **Deviations the pull request lists:** T5's B4 and T6's B2 wait for PR 5c's coded blocks and marshal; T17 reads stalled asks through the resolver's fetch gauges; PR CI runs shorter versions of T5, T6 and T17.

**Attached:**
- `CLAUDE.md`, `sim/README.md`, `vendor/commonware-consensus.patches/0005-test-only-l3-hooks.patch`
- the spec pages this touches: `docs/spec/consensus.md` Patch 3 (L1–L5), Patch 5 (H1–H3), "L3 recovery checks", and the T3–T6 and T17 rows
- the diff, from `git diff spike/s1-sim-harness...HEAD` (PR 5a, #20, is its base)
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
