# M1 slow rejoin (#92): Codex round 1 of 1 (tests and measurement)

Verbatim. Disposition: every finding Medium, no High; all applied (launch times measured, drain comment, scoped claims and seeds, option 2 cap, bandwidth units, BV2 as first stall suspect).

---

## Verdict

**Approve with fixes.** Patch 3 explains the recorded late-start trace. The timing summary overstates the measurements, option 2 needs a bound on reply-triggered requests, and the restart diagnosis omits BV2. I reviewed `origin/main...HEAD` against the vendored pin and local Commonware sources. `git diff --check` passed. Simulation results and stock-CW timings are unverified in this review.

## Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [slow-rejoin-findings.md:20](/home/nate/kestrel-wt/rejoin/docs/research/slow-rejoin-findings.md:20) | The trace supports the recovery sequence, but the write-up makes it exclusive. | With no known proposal, `verifier.rs:113,158,541,601` confirms the verified-quorum shortcut and skips pending notarize/finalize verification. Term length 1 leaves future leaders unstamped, but `try_construct_nullification` works without a proposal, including in admitted future views. L2 also still sends entry certificates on peer retries. L3 starts on the local nullify retry, and `produce` prefers the highest finalization only when it covers the request. Marshal gap repair needs a known anchor. I found no mechanism that should have recovered this particular trace sooner. | Scope the claim to the trace and name the bypasses. Patch 3’s removed broadcasts and `admits_certificate` confirm that a received stock finalization can advance the voter immediately. Time to first vote with broadcasts restored is **unverified**. |
| Medium | [slow-rejoin-findings.md:51](/home/nate/kestrel-wt/rejoin/docs/research/slow-rejoin-findings.md:51) | The timing summary contradicts its own table. | At 200 ms late, the table includes a 168 ms first vote and a 165 ms first finalization. At 400 ms late, the four-seed probe reports 6.552–6.633 s, while STATUS gives 3.6 s for the scenario’s separate seed. | Name the seeds and scope the ranges to runs that missed the leader. Mark the 6e attribution as an inference unless its trace confirms the same transitions. |
| Medium | [start_staggered](/home/nate/kestrel-wt/rejoin/sim/src/coded/run.rs:246) | `Joined` uses scheduled offsets while launch can slip. | Peers and links are preconfigured, with isolated genesis stores and test observers. Channels register at launch, before engine release. Pinned simulated P2P checks for a channel on delivery, so packets already in flight can arrive after registration. A group’s registration can delay the next group, and `started` installs load and task handles only after all launches. | Record actual launch times and state what the clock measures. Take the minimum directly over finalization reports. The vote minimum correctly selects the first non-nullify send at the tap. Document the idle scope and either enforce the README’s per-member 20 s bound or describe the actual shared observation window. |
| Medium | [Scenario drain](/home/nate/kestrel-wt/rejoin/sim/src/scenarios/m1_staggered_start.rs:68) | The drain comment promises more than the filter provides. | Queued finalize votes and existing certificates can still yield reports. M3 reads the full ledger and fails on missing ancestry, so the tail does preserve reports from the healthy window. Suppressing new finalize traffic changes what can happen during the drain. | Describe the tail as a bounded drain and keep every report in the M3 check. |
| Medium | [Options](/home/nate/kestrel-wt/rejoin/docs/research/slow-rejoin-findings.md:85) | One open ask does not bound successive asks. | Option 1 preserves the resolver’s coalescing and same-view deduplication. Option 2 can follow successive valid replies indefinitely as views advance. The 2.2 s and 1.2 s vote estimates are **unverified**. Option 3’s figures are per recipient at minimum quorum: 12,420 and 211,140 signature bytes, plus encoding. Fanout is about 75 KB and 26.6 MB per sender per certificate. | Cap immediate follow-ups and return to timer-driven recovery. Label the estimates and bandwidth units. |
| Medium | [Stall restart](/home/nate/kestrel-wt/rejoin/docs/research/slow-rejoin-findings.md:74) | A counted reply establishes resolver verification and forwarding, while the certification outcome and blocking stage remain **unverified**. | Coded marshal’s restart path fetches the candidate and parent, then invokes `App::verify`. [BV2](/home/nate/kestrel-wt/rejoin/crates/node/src/app.rs:145) waits indefinitely on a block over 10 s old, before AP5. If view 163’s block predates the kill, the 10 s downtime plus the retry makes BV2 the first suspect. | Trace voter acceptance, candidate age at BV2, and the certification verdict before attributing the stall to ancestry. |

## Missing tests

- Assert that the late seed misses the leader vote and trace its recovery certificate. Compare with routine broadcasts restored on the same seed.
- Reproduce the stall restart with candidate age and certification-stage events. If option 2 is chosen, test its follow-up cap under successive valid replies.

## Anything to simplify

- Keep the timing table as the source for measured ranges and link to it from STATUS.