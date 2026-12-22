# M1 BV2 has no lower bound (#95): Codex round 1 of 3

Verbatim below. Disposition: approve with fixes, no High.
- Medium (deleted recheck): fixed. The wall clock can step back, so `before_answering` is restored with BV2's upper bound only; the code diff is now just the lower bound's removal. A backward-step test was not added: the deterministic runtime's clock never steps back, and this restores the reviewed loop.
- Medium (the requirement's scope): the guarantee is stated in decision 0050. Certification, through the gate or the embedded-context path (both call `App::verify`), never waits on a block's age, only on AP4, AP5 and, for a block over 1 s ahead, the clock: the upper bound the owner kept.
- Medium (the scenario's observable): the limit the owner accepted on #94 (round 3; the negative control). The spec's proof line now names the negative control (it fails at seed `0xb2` with the old bound, run on main before the fix).
- Low: decision 0050 measures V2 in chain time and qualifies the old bound as each verifier's; the design's expiry sentence says chain time; spec and README say the wait ends within 1 s and old blocks still wait on AP4 and AP5.
- Missing test (an old block with and without a gate): both paths call `App::verify`, which `old_block_verifies` covers.

---

## 1. Verdict

**Approve with fixes.** Dropping the 10 s lower bound removes the age-based stall on both coded-marshal verification paths. I found no remaining runtime dependency on that bound in the node or sim. BV1, AP2, AP4, AP5, marshal’s durability gate, and WAL-before-publication still hold. The reason given for deleting the upper-bound recheck is incorrect for the pinned wall clock. [App](/home/nate/kestrel-wt/bv2drop/crates/node/src/app.rs:286) · [Marshal](/home/nate/kestrel-wt/bv2drop/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:442) · [WAL](/home/nate/kestrel-wt/bv2drop/crates/execution/src/store/commit.rs:414)

## 2. Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [App answer](/home/nate/kestrel-wt/bv2drop/crates/node/src/app.rs:294), [AP4 watcher](/home/nate/kestrel-wt/bv2drop/crates/node/src/clock.rs:42) | A pre-rollback BV2 check can survive the pause. | Pinned Tokio `Clock::current()` reads `SystemTime::now()`. A block can pass BV2, wait on the store, then answer after a backward step and the 60 s pause while still more than 1 s ahead. AP4 clears a flag after a timer. [Pinned runtime](/home/nate/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/commonware-runtime-2026.11.0/src/tokio/runtime.rs:706) | Keep the pre-answer loop with the upper bound only. Check AP4/AP5 again if the time wait suspends. Correct the monotonic-clock rationale. |
| Medium | [Coded certification](/home/nate/kestrel-wt/bv2drop/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:1118) | The requirement that certification never waits on BV2 is broader than decision 0050. | A matching fresh gate awaits `App::verify`. A missing, dropped, or recoverable gate reaches embedded-context verification, which calls the same method. Assigned-shard checks permit notarization before BV2, so a future-dated notarized block can still wait on either route. Staged local proposals and boundary re-proposals have separate durability paths. [Gate](/home/nate/kestrel-wt/bv2drop/vendor/commonware-consensus/src/marshal/application/gates.rs:314) · [Embedded path](/home/nate/kestrel-wt/bv2drop/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:569) | State the guarantee for the removed age bound. If the unconditional requirement is intentional, it needs owner resolution with the retained upper bound. |
| Medium | [Restart scenario](/home/nate/kestrel-wt/bv2drop/sim/src/scenarios/m1_stall_restart.rs:44) | The assertion can pair a replayed success with unrelated execution and accepts any qualifying higher view. | Journal replay emits the same certification report as live completion. Delivery can satisfy the execution predicate. The later vote proves progress after the matched report. [Replay](/home/nate/kestrel-wt/bv2drop/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1181) · [Delivery](/home/nate/kestrel-wt/bv2drop/crates/node/src/store.rs:339) | Match the replay target’s view and commitment to live completion, or narrow the README and spec claims to the observed regression and its negative control. |
| Low | [Decision 0050](/home/nate/kestrel-wt/bv2drop/docs/decisions/0050-bv2-has-no-lower-bound.md:24), [design](/home/nate/kestrel-wt/bv2drop/docs/design/kestrel-testnet-plan.md:209) | The design implies wall-clock expiry, and the decision overstates the old 10 s guarantee. | V2 measures a strict 600,000 ms against the including block’s timestamp. Its earliest legal time is parent time + 50 ms. The old bound used each verifier’s clock. Parent lag can accumulate across successive backdated blocks as well as nullified views. | Describe expiry in chain time and qualify the old bound as local. In the spec and node README, say the wait ends when the timestamp is within 1 s and that old blocks still face AP4/AP5 waits. |

C3’s one-sided math is sound under its clock assumptions. Earlier certified time advances anchor expiry and can produce a P2 stale result sooner. V2’s 12,000-header lookup bound still follows from BV1 spacing. Mempool `recent` can stay eligible longer in wall time because it uses the committed tip, while RT0 already measures retention from that tip’s certified time. BP1 still waits for parent time + 50 ms and an honest leader stamps from its local clock.

## 3. Missing tests

Add a backward clock step between entry and verdict, then clear AP4 while the block is still ahead. Exercise an already-old notarized block with a matching fresh gate and without one. Rerun `0xb2` with the old bound restored.

`old_block_verifies` covers prompt acceptance and bad-root refusal. `verify_verdicts` retains its store verdict cases. `verify_rechecks_before_answering` covers AP4 on both verdicts and aging during a store wait. It uses a monotonic clock and does not flip AP5’s gap.

## 4. Anything to simplify

Keep Patch 8 out. If the sim records live completion directly, drop the execution-timestamp proxy.

`git diff --check` passed. Cargo tests, Clippy, and the reported `0xb2` results and negative control are **unverified** in this read-only review.
---

# Round 2 of 3

Verbatim below. Disposition: approve with fixes, no High, and no Medium that changes behaviour, so no round 3 (process rules). The Medium is the proof claim: the spec and sim README now describe what the scenario asserts (a certification report after store execution, of a block built over 10 s before, then a later vote) and its seeded negative control. Lows: BV2's two checks and its 1 s threshold are stated consistently, and the guarantee is limited to age; wallet-trust J and the design attribute BV2 to application verification, which gates certification. Missing tests (a clock rollback, AP5 changing in the wait, old blocks with and without a gate): not added. The deterministic clock never steps back, the restored loop is the reviewed one, and both marshal paths call the same `App::verify`.

## 1. Verdict

**Approve with fixes.** Round 1’s code fix is in place. `App::verify` checks BV2’s upper bound on arrival and before either verdict. An old block has no age-based wait and receives the normal BV1/AP2 verdict, subject to AP4 and AP5. The pinned Tokio clock reads `SystemTime::now()`, which can step backward. AP4 clears its pause after 60 seconds, so it cannot replace the upper-bound recheck. I found no remaining runtime dependency on the 10 s bound in the node or sim. [App](/home/nate/kestrel-wt/bv2drop/crates/node/src/app.rs:227) · [Clock watcher](/home/nate/kestrel-wt/bv2drop/crates/node/src/clock.rs:42) · [Pinned runtime](/home/nate/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/commonware-runtime-2026.11.0/src/tokio/runtime.rs:706)

A matching fresh gate and the missing, dropped, or recoverable gate paths all reach the same application check. A valid old notarized block can therefore certify on either route. Staged local proposals and epoch-boundary re-proposals retain their existing durability paths. A **future-dated** notarization can still wait on BV2 through either verification route. The age-based guarantee holds across all paths, and the hard rules on execution, block durability, and WAL-before-publication remain intact. [Coded marshal](/home/nate/kestrel-wt/bv2drop/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:1118) · [Gate recovery](/home/nate/kestrel-wt/bv2drop/vendor/commonware-consensus/src/marshal/application/gates.rs:314) · [WAL](/home/nate/kestrel-wt/bv2drop/crates/execution/src/store/commit.rs:414)

## 2. Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [Execution BV2](/home/nate/kestrel-wt/bv2drop/docs/spec/execution.md:139), [sim README](/home/nate/kestrel-wt/bv2drop/sim/README.md:67) | The test’s proof claim still exceeds its assertions. | The test accepts any qualifying higher view. Journal replay and live success emit the same report, and the execution timestamp can come from unrelated store work. The reported negative control supports the seeded regression. [Predicate](/home/nate/kestrel-wt/bv2drop/sim/src/scenarios/m1_stall_restart.rs:44) · [Replay](/home/nate/kestrel-wt/bv2drop/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1181) | Describe the observed certification report, later vote, and seeded negative control. To retain the stronger claim, identify the replay target and assert live completion for its exact view and commitment. |
| Low | [Decision 0050](/home/nate/kestrel-wt/bv2drop/docs/decisions/0050-bv2-has-no-lower-bound.md:14), [execution change log](/home/nate/kestrel-wt/bv2drop/docs/spec/execution.md:231) | Round 1 left contradictory timing text. | The decision and change log still say the recheck was deleted or done once. The failure table says the clock must reach the timestamp, and the decision calls the wait bounded. BV2 resumes within 1 s, with no fixed elapsed-time limit supplied by BV2 itself. | State both checks and the 1 s threshold consistently. Limit the guarantee to age-based waiting. |
| Low | [Wallet C3](/home/nate/kestrel-wt/bv2drop/docs/spec/wallet-trust.md:406), [design](/home/nate/kestrel-wt/bv2drop/docs/design/kestrel-testnet-plan.md:209) | “Voters accept” obscures which step enforces BV2. | Assigned-shard validation can release a notarize vote while `App::verify` remains pending. [Shard path](/home/nate/kestrel-wt/bv2drop/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:1012) | Attribute BV2 to application verification before certification on the ordinary remote-block path. |

C3’s one-sided bound is sound under its stated clock assumptions. Lowering certified time moves anchor expiry earlier and can make a result appear stale sooner. V2 still uses a strict 600,000 ms of chain time. A backdated block can extend eligibility in wall time, and a lagging committed tip can likewise keep a mempool `recent` reference eligible longer. BV1’s 50 ms spacing still supports V2’s 12,000-header lookup and RT0’s 72,000-height retention. BP1 still waits for parent time plus 50 ms and normally stamps the leader’s clock. [V2](/home/nate/kestrel-wt/bv2drop/docs/spec/execution.md:84) · [Admission](/home/nate/kestrel-wt/bv2drop/crates/node/src/pool/admission.rs:215) · [RT0](/home/nate/kestrel-wt/bv2drop/crates/node/src/start.rs:40) · [BP1](/home/nate/kestrel-wt/bv2drop/crates/node/src/propose.rs:9)

## 3. Missing tests

`old_block_verifies` asserts prompt acceptance and wrong-root refusal. `verify_verdicts` retains the store verdict and ancestry cases. `verify_rechecks_before_answering` exercises AP4 for both verdicts and aging during a store wait. Add a controllable wall-clock rollback between entry and verdict, with AP4 cleared while the block remains ahead. Exercise AP5 changing during the wait, and an old notarized block with a matching pending gate and with no gate.

`git diff --check` passed. Cargo tests, Clippy, and the reported `0xb2` run and negative control are **unverified** in this read-only review.

## 4. Anything to simplify

If the sim records live completion for the exact replay target, remove the unrelated execution-timestamp proxy. The shared `App::verify` is sufficient for the age fix.