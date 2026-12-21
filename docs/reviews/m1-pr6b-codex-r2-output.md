**Verdict: reject.** Round 2 found another High in request routing. Per the owner’s stop rule, return the scheduling decision to the owner. FIFO still exposes live requests to O5’s backlog. Whether Kestrel needs separate scheduling after Commonware bounds deferred work is unverified. Reviewed `82f5bab` against the pinned sources. Test execution, mutation results and measured latencies are unverified.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `store.rs:207–215`, `gate.rs:134–147` | An older request can reserve the writer before it can run. | While delivery holds the lock, an older build, including `propose`’s second build, can take the permit and queue. The current view then waits for both. Tokio 1.54.1 also queues `holds` behind earlier writers. | If scheduling stays, select at writer availability. |
| High | `gate.rs:98–105`, `app.rs:179–190`, `CLAUDE.md` | Kestrel’s waiting memory has no fixed bound. | Cancellation removes dead entries. Live Commonware deferrals can still accumulate during a stall, each retaining a waiter and potentially an ancestry suffix. | Bound abandoned deferrals through Commonware and preserve embedded-context recovery. |
| Medium | `store.rs:215–229`, AP7 | Finalization can race the spawned worker’s start. | `Update::Tip` can advance the cutoff after the caller’s check and before the worker runs. | Recheck in the worker before serving. |
| Medium | `app.rs:173–200` | A moving tip can leave verification waiting for an obsolete ancestor. | `holds` can resume after a sibling or the candidate commits. A false lookup or `Missing` can then trigger a fetch using the old floor. Pinned `ancestry.rs:251–270` allows that fetch to stay pending. | Replan on tip movement and stream exhaustion. |
| Medium | `app.rs:283–295`, AP4/AP5/BV2 | Refusals bypass the answer-time checks. | A refusal after a store wait returns `false` during pause, catch-up or an expired window. The success loop sleeps or parks. | Recheck both verdicts. |
| Low | AP3, 0042, O5, STATUS | The docs overstate FIFO and the latency guarantee. | AP7 and both READMEs describe the mechanics. Decision 0042, O5 and STATUS overstate the outcome. | Qualify the claims and scope AP3’s FIFO wording. |

Cancellation ownership and `Waiting::drop` look sound. Handover sends outside the mutex. `Store::holds` is read-only. The walk progresses through validated ancestors and retries eviction. Within one epoch, `Stale` is safe once Simplex learns the finalization. Marshal’s tip can lead the voter, and finalized delivery proceeds independently.

**Tests.** All five named tests have meaningful failure assertions.

- Delivery contention, second-build routing and finalization between spawn and first poll.
- Sibling or candidate commit during a stalled fetch, plus eviction with exact read counts.
- Refused verification during pause, catch-up and BV2 expiry.
- Coded marshal ahead of the voter, plus epoch rollover before multi-epoch wiring.