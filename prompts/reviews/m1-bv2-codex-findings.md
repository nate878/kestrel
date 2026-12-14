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