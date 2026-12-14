# M1 BV2 hang (#94): Codex round 1 of 3

Verbatim below. Disposition: approve with fixes, no High.
- Medium (sim observable): fixed. The probe now records every Certification report (`Probe::certified`). The scenario requires a new certification (above every view the member certified before its kill) of a view whose block was built more than 10 s before, within 10 s of the restart; then a vote in a later view. Seed `0xb2`: view 91, block 15.3 s old, certified 5.2 s after the restart. It still fails without the fix.
- Medium (BV2 does not withhold the coded notarize vote): wording fixed in decision 0050, the upstream draft and the failure table, which now says a certification claiming the gate of a pending `verify` waits on it.
- Low: trait docs name coded marshal; patch index lists 0008.
- Missing test: `certifying_skips_the_window` now also refuses a wrong state root through `verify_notarized`.
- Simplify (fold the new CW test into the gate-cap test): not taken. The new test asserts certification succeeds while `verify` never resolves; the gate-cap tests assert cancellation and use an always-true app.

---

**Verdict: approve with fixes.** Patch 8 preserves the execution, validation, and durability requirements for finalization. Fix the restart regression’s assertion and clarify where BV2 actually gates progress.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [m1_stall_restart.rs:42](/home/nate/kestrel-wt/bv2/sim/src/scenarios/m1_stall_restart.rs:42) | The sim measures later voting but does not establish that the replayed block certified within 10 s. | The probe keeps the first timestamp per view across restarts, so filtering by restart time can omit a replayed notarization. A nullification can also advance the voter without certification. The loop accepts a matching vote before checking the deadline. | Use the ledger’s ordered reports after restart, identify the replay target, and require a successful certification of that exact view and commitment by the deadline. Keep the later vote as a separate progress assertion. |
| Medium | [Upstream draft:18](/home/nate/kestrel-wt/bv2/docs/research/cw-verify-notarized-issue.md:18), [decision 0050:18](/home/nate/kestrel-wt/bv2/docs/decisions/0050-certify-skips-bv2.md:18) | The rationale implies BV2 can withhold a coded notarize vote. | Coded marshal starts application verification in the background and releases the voter’s verification receiver on assigned-shard validation. BV2 can hold up certification through that background task. This behavior predates Patch 8 and is already described in B1. | Describe BV2 as a check on the fresh **application verification** path. Make the failure table explicit that an already-running fresh verification can still hold certification pending. |
| Low | [Application docs:546](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/lib.rs:546), [patch index:11](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus.patches/README.md:11) | The trait docs imply all marshal variants dispatch the hook, and the patch index ends at 7. | Only coded marshal calls the hook. Standard deferred marshal still calls `verify`. | Name coded marshal in the trait docs and add Patch 8 to the index. |

`Stage::Certified` is entered through embedded-context certification. Simplex requests it for the proposal matching a notarization. `gates::drive` can reuse the matching gate or recover within that same certification request. Neither route marks the proposal locally verified for a notarize vote. Epoch-boundary re-proposals retain Commonware’s existing special paths. The default RPITIT forwards the existing `Send` future directly, and the node and sim use `App` without an application wrapper that needs forwarding.

Both application methods share AP4, AP5, and the store verdict, including BV1, V, and root checks. Coded marshal still validates the commitment, context, and parent linkage before dispatch, and requires a durable write before returning success. Finalized delivery retains WAL-before-publication ordering.

**Missing tests.** The Commonware test distinguishes the two callbacks and requires successful certification after gate eviction. The node test covers both sides of the clock window on a valid block. Add one out-of-window invalid-block case, such as a bad state root, that must return `false` through `verify_notarized`. Strengthen the sim as above.

**Simplify.** Fold the gate-eviction dispatch assertion into the existing gate-cap regression if it can retain both cancellation and successful-certification assertions.

**Verification.** Patches 0003–0008 applied in memory to the pinned source and reproduced all 124 vendored source files byte for byte. Patch 8 exactly matches the vendored diff, formatting passed, and the pinned draft citations check out. Cargo compilation and test results are **unverified** because the checkout is read-only. The published archive checksum, the `2e8d90c01` comparison, and the absence of an upstream issue or PR are also **unverified**.
---

# Round 2 of 3

Verbatim below. Disposition: approve with fixes, no High.
- Both Mediums (a replayed certification could pass; age and identity loose): fixed by `certified_live`. The probe records each Certification report with its block digest, and each store request that executed blocks. The scenario accepts only a report of a block (matched by digest) built more than 10 s before the restart, with member 6's store having executed blocks between the restart and the report. A replayed certification executes nothing. Negative control: without Patch 8 the run still fails at seed `0xb2`.
- Low: the failure table says a failed certification times out the view and names BV2's two checks; decision 0050 cites consensus B1.
- Missing test (crash after the journal sync): not added; the execution requirement above excludes a replay regardless of where the kill falls.
- Simplify (fold into the gate-cap test): not taken, as in round 1.

Suite: `cargo nextest run -p kestrel-sim -p kestrel-node -p kestrel-consensus`: 193 passed; Clippy clean.

## 1. Verdict

**Approve with fixes.** Patch 8 preserves the hard rules. Both application paths retain AP4, AP5, execution and root validation. Coded marshal still requires a valid, durable block before certification succeeds, and finalized delivery still writes the WAL before publishing state. Round 1’s wording and patch-index fixes are in place, along with the wrong-root test. The restart assertion still needs tightening. [App](/home/nate/kestrel-wt/bv2/crates/node/src/app.rs:238) · [Marshal](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:442) · [WAL](/home/nate/kestrel-wt/bv2/crates/execution/src/store/commit.rs:414)

## 2. Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [Restart snapshot](/home/nate/kestrel-wt/bv2/sim/src/scenarios/m1_stall_restart.rs:99) | A replayed certification can satisfy the assertion if it was durable but unreported at the kill. | The voter syncs `Artifact::Certification` before `notify`. The existing `journal-sync-after` hook exposes that gap. Replay emits the same `Activity::Certification` and can advance the voter, so the higher-view vote cannot disambiguate it. The cutoff excludes reports already observed before the kill. Whether seed `0xb2` hits the gap is **unverified**. [Sync hook](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:362) · [Replay](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1181) | Exclude successful certifications already in the stopped voter’s durable journal, or record live success separately in the test tap. |
| Medium | [Age and identity check](/home/nate/kestrel-wt/bv2/sim/src/scenarios/m1_stall_restart.rs:46) | The check can accept a block that aged past 10 s after application verification, and it accepts any matching higher view. | BV2’s last check precedes marshal’s durability barrier and the voter’s journal sync. `Probe::certified` also drops the commitment. [Probe](/home/nate/kestrel-wt/bv2/sim/src/coded/probe.rs:144) | Match the replayed notarization’s view and commitment. Require its block to be over 10 s old at restart, then require live success by the deadline and a later vote. |
| Low | [Failure table](/home/nate/kestrel-wt/bv2/docs/spec/execution.md:187) · [Decision 0050](/home/nate/kestrel-wt/bv2/docs/decisions/0050-certify-skips-bv2.md:23) | Two timing details remain imprecise. | The revised BV2 row correctly describes gate reuse. Assigned-shard validation releases the coded notarize vote independently. The adjacent invalid-block row skips the certification step, and an already-stale block waits at the entry check. [Shard path](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:1017) | Say that a failed certification triggers timeout. Name entry and `before_answering` as the two BV2 checks, and cite **consensus** B1. |

## 3. Missing tests

Use the existing post-sync crash hook to show that replaying an unreported success cannot satisfy the regression. Rerun `0xb2` with Patch 8 dispatch disabled as a negative control.

## 4. Anything to simplify

Fold the new dispatch assertion into `test_coding_gate_cap_cancels_verification`. Both already use the same never-resolving `RecordingVerifyingApp`. Await successful certification in place of the second sleep. [Tests](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/marshal/coding/mod.rs:1784)

Patches 0003–0008 reproduced all 124 vendored source files from the local pinned crate. Test execution, published archive checksum, and upstream-main claims are **unverified**.
---

# Round 3 of 3 (budget used)

Verbatim below. Disposition: approve with fixes, no High.
- Medium (the scenario's observable, third round in this area): partly applied. The later vote must now follow the matched certification. Not done: Codex's full fix, recording live success at the voter's `notify`, which needs a new voter hook (a new mechanism). Recorded as a limit in `certified_live`'s doc: store execution in the span could come from marshal's delivery, so the observable is not proof on its own. Non-vacuity rests on the negative control: at seed `0xb2` the run fails without Patch 8 (no qualifying certification within 10 s; tip 60). For the owner if a stronger observable is wanted.
- Low: failure table splits BV2's two pending points from the ancestry row and qualifies the timeout to the current view; decision 0050 likewise.
- Simplify: not taken, as in rounds 1 and 2.

## 1. Verdict

**Approve with fixes. No High findings.** Patch 8 preserves the hard rules. Both application paths retain AP4’s pause, AP5’s ancestry and gap checks, and the store’s execution and validation. Coded marshal still requires a durable block before reporting successful certification. Finalized delivery retains WAL-before-publication ordering. [App](/home/nate/kestrel-wt/bv2/crates/node/src/app.rs:238) · [Marshal](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:442) · [WAL](/home/nate/kestrel-wt/bv2/crates/execution/src/store/commit.rs:414)

Round 3 fixes digest matching and checks age at restart. The reported negative control is evidence of non-vacuity for seed `0xb2`. The observable still leaves replay ambiguous. Decision 0050 correctly describes BV2’s effect on certification and finalize voting through a reused gate. The coded notarize vote follows the assigned-shard check independently. [Decision 0050](/home/nate/kestrel-wt/bv2/docs/decisions/0050-certify-skips-bv2.md:18) · [Shard check](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:1017)

## 2. Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [Restart scenario](/home/nate/kestrel-wt/bv2/sim/src/scenarios/m1_stall_restart.rs:48) | `certified_live` can pair a replayed success with unrelated store execution. It also accepts any qualifying higher view and can count a vote sent before the matched report. | Replay emits the same `Certification` report. Marshal delivery can execute a previously finalized block while the voter replays, and the charge records only node and time. The later-vote lookup starts at restart. Whether this occurs at `0xb2` is **unverified**. [Replay](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1181) · [Delivery startup](/home/nate/kestrel-wt/bv2/crates/node/src/engine.rs:319) · [Store charge](/home/nate/kestrel-wt/bv2/crates/node/src/store.rs:339) | Record live success at the voter’s `notify` site. Match the replay target’s view and commitment, keep the age cutoff, and require the higher-view vote after that success. |
| Low | [Failure table](/home/nate/kestrel-wt/bv2/docs/spec/execution.md:187) · [Decision 0050](/home/nate/kestrel-wt/bv2/docs/decisions/0050-certify-skips-bv2.md:23) | The wording still blurs the two BV2 checks and makes timeout unconditional. | An already-stale proposal waits before AP5’s walk. A proposal that ages out during the walk waits at the answer check. Certification failure triggers timeout handling, which ignores past views. [App checks](/home/nate/kestrel-wt/bv2/crates/node/src/app.rs:245) · [Timeout](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/simplex/actors/voter/state.rs:945) | Drop “ancestry still being fetched,” name both pending points, and qualify timeout to the active view. |

## 3. Missing tests

Use `journal-sync-after` to show that a durable, unreported success is excluded on replay even with unrelated store execution. Repeat `0xb2` with Patch 8 dispatch disabled after tightening the assertion.

## 4. Anything to simplify

Drop the execution timestamp log once the live voter event supplies the proof. Fold the gate-eviction dispatch test into the existing cancellation test by awaiting successful certification. [Gate tests](/home/nate/kestrel-wt/bv2/vendor/commonware-consensus/src/marshal/coding/mod.rs:1784)

The local archive matches the recorded pin and cached registry checksum. Patches 0003–0008 reproduced all 130 vendored files byte for byte. Test results, Clippy, the negative control, and upstream-main and issue-search claims are **unverified** in this review.