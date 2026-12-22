# Codex review of S4 PR 3d (#36), after the P5 change

Reviewer: Codex CLI 0.172.0 (`codex exec -s read-only`, run locally at da04ee5; tests not run, read-only sandbox). Saved verbatim.

**Verdict: request changes.** A second builder can send a proof after P5 disables serving, and returning `Halt` can leave a builder running. Test and Clippy results are **unverified** because the read-only review prevented running Cargo builds.

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `service.rs:136–138,172–204` · P5 | An in-flight builder can send a proof after disablement. | Builder A passes the flag check and awaits its store read. Builder B fails verification and sets `disabled`. A can resume, verify, and send. Jobs dequeued after the flag is set return `Busy`. The existing test gives both builders faulty jobs, so it misses the race. | Serialize the disable transition and final reply handoff under one short lock. Keep store reads, building, and verification outside it. Give the failing job no reply and convert the other builder’s pending reply to `Busy`. |
| High | `service.rs:93–109` · P5, corruption hard rule | `Halt` reaches the caller, but the surviving builder can keep serving. | `run` discards both spawn handles. Commonware ties supervision to the spawning **task**, and `run` can be awaited directly inside a longer-lived task. The surviving builder still owns the queue receiver, so ingress can keep admitting jobs after `run` returns. | Retain cancellation guards. On the first `Halt`, stop admission and cancel and join the builders before returning the original error. Document that the node supervisor must propagate `Halt` to shutdown. |
| Medium | `service.rs:142–148` · P3 | Wall-clock adjustments can defeat the two-second dequeue deadline. | Commonware’s Tokio `Clock::current()` uses `SystemTime::now()`. A rollback can make an old job look fresh, and `duration_since` errors are treated as fresh. | Measure elapsed time with a monotonic timer and keep the check at dequeue, as P3 specifies. |
| Low | `storage.md:239` · P5 | The test description gives two outcomes for the failing request. | The spec says it sends nothing and also says it gets `Busy`. The implementation and test close that job’s oneshot without a reply. | Say the failing job gets no reply and queued and later jobs get `Busy`. Update the stale “stops the node” comment in `build_tests.rs:39–40`. |

**Other checks**

- **Ingress and bounds.** `Ingress` has no store path. The receipt gate uses the caller’s `b` and a copy from `Published`’s separate in-memory lock. The size check precedes the shared 200/s token bucket. `try_send` caps the backlog at 64, with two active builders and one oneshot per accepted job. The service creates no per-request tasks or retries. Completed answers are owned by the caller.
- **Store locking.** The read guard spans one input-read call and drops before `build`. Commonware re-exports Tokio’s FIFO, write-preferring `RwLock`, so incoming readers cannot bypass a waiting commit. A slow read or commit can delay the other side. Under P3’s dequeue check, a job that starts on time can finish after two seconds.
- **Wallet checks.** Both paths encode, decode, and run the wallet verifier against the returned anchor. Kind 1 checks the anchor digest, `mmr_leaves == anchor.height`, and inclusion against `history_root`. The wallet verifier authenticates the proof’s index, and the builder writes the requested index directly. The B1 bounds are enforced on the typed reply’s components.
- **Panic and fixtures.** With `catch_panics = false`, the pinned Commonware task wrapper reports the panic to the runner, which resumes unwinding. An uncaught panic exits the process. The existing test checks propagation to the runner boundary. The node enables execution’s `test-utils` only through its dev-dependency. The modified seed helper is separate from the checked-in receipt-root and wallet vector generators.

**Missing tests**

- Pause a healthy builder after its initial flag check, disable serving from the other builder, then confirm the healthy job gets `Busy`.
- Await `run` directly, inject a store read error while the sibling is active, then verify `Halt`, closed admission, and no surviving builder.
- Roll the test clock backward after admission and verify an elapsed job still gets `Busy`.
- Inject an oversized proof component through the service and verify disablement and no reply for the triggering job.

**Possible simplifications**

- Keep `Job` internal and move fault injection plumbing entirely behind `cfg(test)`.
- Rename `build::halt` to `refuse` to match its `Refused` result.

## Round 2

Reviewer: Claude (advisor), ran the node tests. Codex had run out of credits.

- Red commit `9409e20` fails exactly `backwards_clock_counts_as_late`, `disabled_while_building_answers_busy` and `store_error_stops_builders`.
- Head passes all 15 node tests.
- The owner merged the PR (#36).
