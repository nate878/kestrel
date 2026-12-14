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