**Verdict: reject.** Reviewed `a0e0a92` against pinned Commonware. Tests, mutation results, and production timings are **unverified**.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `CLAUDE.md`, `app.rs:217`, `:318` | Live application work lacks a bound during a finality stall. | Coded marshal keeps unclaimed deferrals after Simplex drops its receiver (`marshaled.rs:1004–1013`, `gates.rs:159–203`). They can retain ancestry or FIFO waiters. An exhausted walk wakes every 50 ms until commit moves. | Bound abandoned deferrals in Commonware and preserve embedded-context recovery. |
| High | Decision 0042:15–20 | The two-thirds utilization argument fails. | `build.rs:53–61,139–155` executes transactions during fill, then certifies by executing again. BP1 spaces timestamps along a branch. Deferred verifications and deliveries can reach the writer in bursts. | Keep FIFO and measure full writer service, queue wait, and deadline misses under burst load. |
| Medium | `app.rs:175–200` | A walk can wait for ancestry the store has since cached. | `next_or_moved` observes committed height alone. A concurrent certification can supply the missing state at the same height while the stream is pending or exhausted. | Wake on relevant cache changes and replan. |
| Medium | Decision 0042:20, AP3 | The planned latency assertion can miss the failure. | Simplex arms its deadline at view entry (`voter/state.rs:393–405`). Success-only timing misses timeouts and cancellations. STATUS already records a roughly 6 s restart rebuild. | Count misses against actual view deadlines and specify the allowed restart interruption. |
| Low | AP2/AP3/AP5, STATUS, READMEs, O5 | Coverage and behavior are overstated. | AP2’s context negatives and AP5’s sibling case are absent. STATUS omits the tenth test. FIFO starts at lock acquisition. O5 conflates live tasks with completed gate entries. The execution README’s `holds` description matches. | Correct the claims and scope. |

Both application success paths require store certification. Writer work survives caller cancellation. Marshal receives delivery acknowledgement after commit. Both verification verdicts recheck AP4/AP5/BV2. `holds` is read-only. The ancestry race preserves CW’s stream-owned fetch and sleeps between checks. A pruned archive miss maps to `ForeignBranch`; reachability through M1 marshal is **unverified**.

**Missing tests**

- Sibling commit, same-height cache fill after exhaustion, and eviction during a writer wait. Existing tip and depth assertions can catch their targeted regressions.
- AP5 gap at answer time for both verdicts, plus refused BV2 expiry. Existing pause and successful BV2 cases can fail.
- Verify cancellation after dispatch and a proposal cache assertion before recertification.
- Loaded deadline misses and recovery. The simulated timeout bounds yielding hangs, while a single non-yielding poll can still hang.