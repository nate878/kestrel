**Verdict: reject.** A valid state-sync history can prevent restart. All five new tests passed in the existing test binary. A fresh build is unverified.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `engine.rs:218,430` / AP6 | Restart can require legitimately absent genesis. | A node synced with `b > 0` starts via `Start::Floor`, so marshal never stores height 0. At X+2 the WAL drops X’s synced entry (`handover_tests.rs:196`). Restart demands genesis even with an archived finalization. | Make the canonical genesis anchor available independently of retention. |
| High | `engine.rs:234–262,290–351` | Engine shutdown is incomplete. | Pause and delivery are siblings of the returned task. Marshal and shards can exit while the task waits on delivery and Simplex. Store requests deliberately finish under the store context. | Spawn pause and delivery inside the engine, supervise component exits, and document store-request completion. |
| High | `CLAUDE.md` / CW `core/actor.rs:336`, `voter/actor.rs:1122,1151` | Reachable disk errors panic. | Genesis writes and journal open/replay use `expect`. Invalid archived floors also assert in `simplex/config.rs:113`. Q7’s runtime policy makes these fatal. | Propagate storage failures through CW’s task results and validate the archived floor before construction. |
| Medium | Decision 0047 / F4 | Archive sizing delays descriptor exhaustion. | Freezer keeps key and value sections open. At four 1 MiB blocks/s, block values alone add about 338 sections/day. The ordinal size is format-bound. | Set a bounded retention policy before long-running deployment. |
| Low | Task 6 / decision 0047 | Docs overstate coverage. | Task 6 names absent APIs. Channel docs claim registration that the engine delegates to callers. F6 measures 1,378 **blocks**, so it cannot establish a six-view-section estimate. | Update the plan, channel docs, decision and STATUS. |

CW covers a stale synced floor with its recovered cutoff. Simplex verifies the archived floor, skips journal artifacts at or below it, and replays newer ones. A stored genesis passes CW’s anchor check when its persisted commitment equals the recomputed one. The reporter chain is correct. The voter publishes journal-synced own votes through `OwnVotes`, and replay reaches `OwnReported`.

CW’s helpers give conservative frame bounds. `Framed` preserves capacity. C2 is **251,017,216 bytes**. Burst-1 refusal is real and can affect a subset of recipients, so 6e should count per-peer refusals. The 256-view sections change physical retention, while D1’s write guard and sync handles remain in force.

**Missing tests**

- Restart after sync past genesis retention, both with a stale synced floor and after X+2, with a populated voter journal.
- Abort during delivery and independently close marshal or shards. Assert shutdown and store consistency.
- Inject archive corruption and startup I/O failures. Assert a typed stop.
- Encode actual boundary frames and check delegated capacity. Assert the assembled engine config, since the current test checks only the elector helper.