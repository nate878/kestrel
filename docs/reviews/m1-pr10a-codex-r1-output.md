# M1 PR 10a: Codex round 1 output (verbatim)

**Verdict — approve with fixes.** Both loops now use monotonic elapsed time, so frames from the first connected peer cannot consume the second peer’s retry budget. The diff preserves B1’s loopback assertions and changes only the test harness and status log. No hard rule is weakened, and no write, decoder, or production queue path changes.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | [net_tests.rs:86](/home/nate/kestrel-wt/pr10/crates/node/src/net_tests.rs:86), [net_tests.rs:124](/home/nate/kestrel-wt/pr10/crates/node/src/net_tests.rs:124) | A closed receiver can now busy-loop until the 10 s or 30 s deadline, then report a missing frame. | Commonware returns `NetworkClosed` when its mailbox closes. Both matches discard that ready error and immediately retry. The old loop capped this path at 100 iterations. [Pinned receiver](/home/nate/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/commonware-p2p-2026.11.0/src/authenticated/channels.rs:157) | Fail the test immediately on a receive error and identify the phase. |
| Low | [net_tests.rs:84](/home/nate/kestrel-wt/pr10/crates/node/src/net_tests.rs:84), [net_tests.rs:122](/home/nate/kestrel-wt/pr10/crates/node/src/net_tests.rs:122) | A receive can cross the deadline and satisfy the control after 30 s. | Each iteration races the receive against a fresh 100 ms sleep. The deadline is checked only before the iteration. | Cap each sleep at the remaining time and check the deadline before crediting a control frame. |
| Info | [Handshake B1](/home/nate/kestrel-wt/pr10/docs/spec/handshake.md:148) | The devnet LAN portion of B1 predates this diff and is still pending implementation. | B1 permits non-loopback addresses in devnet builds. The base and branch both reject them in `network()`. [Node guard](/home/nate/kestrel-wt/pr10/crates/node/src/net.rs:123) | Keep the LAN implementation and tests in M2 PR 1a. |

I verified the Commonware registry sources against `2a4fd93`. The pinned Tokio runtime implements `context.current()` with `SystemTime::now()`, so `Instant` is the right choice for the requested monotonic deadline. Native Windows CI excludes `kestrel-node`, and WSL2 execution is **unverified**. [Pinned runtime](/home/nate/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/commonware-runtime-2026.11.0/src/tokio/runtime.rs:706) · [CI matrix](/home/nate/kestrel-wt/pr10/.github/workflows/ci.yml:24)

**Missing tests**

- The failing-first load run (18/50 before, 50/50 after), node suite, and Clippy are recorded in STATUS and independently **unverified**. The focused Cargo run was blocked by the read-only filesystem. [STATUS](/home/nate/kestrel-wt/pr10/docs/STATUS.md:6)
- B1’s named LAN and release-address tests are absent from this branch. They belong with M2 PR 1a.

**Anything to simplify**

- Replace `got` with a flag for A’s expected frame and fail immediately on any other sender. This avoids retaining and copying every received frame.
