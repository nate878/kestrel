**Verdict: approve with fixes.** The 50 ms timer bounds idle wakeups to about 320/s across 16 verifications, plus the cancellable proposal walk. The cost of each lookup still grows with stall depth.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `crates/execution/src/store/mod.rs:454` | Idle polling work grows with speculative depth. | `holds` scans `pending` under the read lock. The cache keeps the entire newest certified path. Each walk’s ancestry buffer and replay work can also grow with depth, alongside the existing F6 cache growth. | Pass parent height and use the existing `(height, digest)` key. Track walk buffers and replay under F6. |
| Medium | `crates/node/src/app.rs:175,194` | A pause or catch-up gap that starts during a store wait can let another fetch start. | Both fetch paths can enter `next_or_recheck` before checking AP4/AP5 again. | Check `until_unblocked` immediately before both fetches. |
| Medium | `sim/src/measure/writer.rs:7` | The command does not reproduce decision 0042’s stated build or display the timing table by default. | `Cargo.toml:43–46` overrides dependencies and `kestrel-crypto` to opt-level 2. Nextest captures successful output. | Override both package settings and add `--no-capture`. Update the stale `#[ignore]` reason at line 154. |
| Medium | 6e plan:268,277 | The current charge hook cannot model 35 ms per commit. | `store.rs:328–332,346–356` charges only executed blocks. Cached delivery can commit with zero executions. | Have 6e charge successful new commits independently of execution count. |
| Low | `crates/node/src/app.rs:159–165` | The doc comment still describes the deleted signal. | No signal implementation, caller, or active test remains. | Describe the timer. |

Commits and same-height fills are seen on recheck. A stopped store produces no verdict. `Missing` can immediately replan once. Repeated no-progress retries require the timer. A race can consume one extra block, and pinned marshal can prefetch its parent (`ancestry.rs:512–548`). Decision 0042 labels the estimate correctly, the execution README names `certify_built`, and STATUS records the owner’s decisions.

The changed test’s new case catches premature completion and failure to notice a same-height fill after EOF. Runtime results are **unverified** in the read-only checkout.

**Missing tests**

- Evict the held parent between lookup and dispatch, then rebuild.
- Make a fetch ready concurrently with a commit or cache fill and count reads.
- Stop the store during a stalled walk and assert no verdict or further polling.
- Keep the stream exhausted and assert retries respect the timer.
- Exercise AP2’s documented wrong-parent-view case.