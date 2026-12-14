**Verdict: reject.** The gate leaves network-driven work unbounded and can put a stale verification ahead of the current view after cancellation. Reviewed commit `2573a12` against pinned Commonware. Test execution and the reported latency figures are unverified.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `gate.rs:70–115`, AP7 | The slot can move on while detached store work is still running. It can also be reserved before the writer is available. | Cancelling a proposal drops its permit while `store.rs:168–191` keeps its write alive. A stale waiter can take the slot behind that write or a delivery. A current verification arriving then waits for both. Finalization also misses permits already handed off. | Choose the newest eligible request when the writer is ready. Keep its permit through detached completion and recheck the finalized cutoff at dispatch. |
| High | `gate.rs:80–95`, `CLAUDE.md` | The waiting map has no bound during a finality stall. | Deferred verifications survive Simplex dropping their receivers. Cancelled acquires also leave entries until release or pruning. O5 describes the upstream backlog. Kestrel adds its own. | Remove cancelled entries immediately and bound deferred work through Commonware’s lifecycle while preserving certifications Simplex can still request. |
| Medium | `app.rs:190–212,244–269,293–297` | AP4, AP5 and BV2 checks can expire during waits. | The walk checks the pause and gap after fetching the whole suffix. Gate and writer waits can outlast earlier checks, and verification never rechecks BV2 before returning. | Recheck between reads, at store dispatch, and before emitting a verdict or proposal. Release the permit before waiting. |
| Medium | `app.rs:181–210`, `commit.rs:156–185` | AP5 reads past cached state and can use an obsolete floor. | With block 1 cached and block 2 missing, verifying block 3 reads both. `Missing.from` is committed + 1. If delivery advances while fetching, the old target still drives the walk. | Stop at a held ancestor and retry on committed-tip movement or stream exhaustion. |
| Low | Issue draft:13–21, decision 0042 | The lifecycle and latency claims are too strong. | CW also removes gates on claim and epoch retirement. `min_active` is derived from finalization, so it does not advance through a finality stall. | Correct O5 and the draft, and qualify the measurement in a follow-up record. |

CW validates context, link and height. Both successful app paths require store certification. Simplex skips certification through its finalized view. Delivery commits before acknowledging, then updates admission. Gaps and store errors exit without ack. Normal dispatch bounds the queue. Live floor installation clears CW’s ack tracking. No lock cycle exists among this diff’s callers.

**Missing tests**

- Current-view priority with cancelled builds, second acquire, delivery contention and finalized handoff.
- Cached grandparent, sibling or candidate commit during fetch, and exact read counts.
- Pause or BV2 expiry during a wait, real watcher recovery, and extreme timestamps.
- Delivery gap and store fault without ack, plus wrong context through coded marshal.