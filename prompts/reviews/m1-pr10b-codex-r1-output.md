# M1 PR 10b: Codex round 1 output (verbatim)

**Verdict: approve with fixes.** The production code sets Commonware’s `lookup.dial_frequency` to 50 ms for clients and keeps both node networks at the pinned 500 ms default. The sub-second test can fail with the correct configuration.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [net_tests.rs:258](/home/nate/kestrel-wt/review/crates/node/src/net_tests.rs:258) | The latency test can fail while the node listeners are starting. | `net.start()` spawns the listener, then the test starts the client without waiting for the bind or peer registration. Commonware’s `lookup/actors/listener.rs:214–257` can refuse an early connection. A failed first attempt consumes the one-second per-peer cooldown in `lookup/actors/tracker/record.rs:140–155`, so a successful retry can still miss the assertion. | Assert the exact intervals on the production configuration paths and keep loopback delivery under a generous deadline. Keep the timing comparison as a benchmark. |
| Low | [node README:47](/home/nate/kestrel-wt/review/crates/node/README.md:47), [handshake B1](/home/nate/kestrel-wt/review/docs/spec/handshake.md:148) | The README presents sub-second linking as a guarantee. B1 has no cadence rule for the test to enforce. | `lookup/actors/dialer.rs:188–215` schedules at most one eligible peer per tick. TCP and handshake completion also depend on readiness, cooldowns, and timeouts. | Record the 50 ms client and 500 ms node intervals in B1, and label the sub-second result as a four-node loopback measurement. |
| Info | [handshake B1](/home/nate/kestrel-wt/review/docs/spec/handshake.md:148), [net.rs:132](/home/nate/kestrel-wt/review/crates/node/src/net.rs:132) | The branch already differs from B1’s devnet address policy. | The loopback guard is identical in 10a and 10b. The milestone plan schedules non-loopback support and its LAN test for M2-1a. | Track under the planned M2-1a work. |

The diff adds no writes and leaves vote durability, quorum, finalization, signature formats, deterministic execution, and corruption handling intact. I checked Commonware `2026.11.0` against commit `2a4fd93`. The faster cadence can start more distinct outbound attempts in the same window. Those attempts remain bounded by the tracked peer set, one reservation per peer, the one-second cooldown, and the dial and handshake deadlines. Listener quotas and frame limits are unchanged.

**Missing tests**

- Assert 50 ms on the client path and 500 ms on both node paths. The existing four-peer test cannot catch an accidental node override because its fixtures have no outbound peers.

**Anything to simplify**

- Make `CLIENT_DIAL_FREQUENCY` private and keep the benchmark figures in `STATUS.md`.

`git diff --check` passed. The reported failing-first result, benchmark figures, and `devnet_smoke` result are **unverified** here. The read-only workspace prevented the targeted Cargo run. Native Windows CI excludes the node and CLI. WSL2 behavior is **unverified**.
