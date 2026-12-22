You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 1. This is tests and test tooling (M1 PR 6e, plan `docs/superpowers/plans/2026-12-14-m1-pr6-node.md` Task 7): the simulation's coded runs now drive the real node.

**What it does:** each sim member runs `kestrel_node::start::start` on its own provisioned store, in its own storage namespace (`sim/src/coded/ns.rs`), then `kestrel_node::engine::engine` on the simulated network's five channels registered with `channels::quota`. The sim's stand-ins (dummy block, application, executor, oracle, certifier, marshal archives) are deleted. The load (`sim/src/load.rs`) is real signed transfers. Two `test-utils` hooks in `kestrel-node` feed the sim: the store's charge, extended to report each new commit (`store.rs` `Work`), and a new engine tap (`tap.rs`). `m1_stall_recover` gains the F6 checks and decision 0042's deadline-miss bars; `coded_smoke` and T10's healthy runs assert that no own vote is refused at the vote sender's rate limit (decision 0047). The choices are in `docs/decisions/0048-m1-pr6e-sim-drives-the-node.md`.

**Review** `git diff origin/main...HEAD`.

## Check

1. **Release builds are unchanged.** Everything new in `kestrel-node` is under `cfg(any(test, feature = "test-utils"))`, and with the tap or the charge present the node behaves the same: the wrappers forward the same activity and return the inner reporter's answer, and the charge only adds simulated time. Is anything reachable without `test-utils`?
2. **Do the checks still test what they claim?**
   - M3, D4 and V4/V5 through the tap (`coded/probe.rs`, `observer.rs`); B3 at each finalize release (`coded/durable.rs`, now reading `m<i>-marshal-cache-cache-0-*` with 256-view sections).
   - `m1_stall_recover`'s F6 checks and its deadline-miss definition (decision 0048): a notarization reported with no finalize vote from the member. Against CW's voter (`simplex/actors/voter/`), can a certification miss its deadline yet be counted as met, or the reverse?
   - The burst count in `coded/votes.rs` `Sent::check`.
   - `s4_catch_up`'s held commit (the charge never resolves for that height) as a crash between `deliver` and marshal's acknowledgement.
3. **Isolation and restarts.** Does `Ns` isolate every partition the node opens? Does `Coded::kill` leave nothing holding a store's blobs, so the restart's `Store::open` succeeds? Can a load or verifier task outlive its member?
4. **The load** (`load.rs`): does it follow decision 0039 D-1 (one transfer at a time until the keys commit) and T2's nonce window? Lock order with the node's delivery task (store read lock, then admission).
5. **Determinism:** is anything in the sim nondeterministic for a fixed seed (hedged signing uses the seed's RNG)?
6. A last pass for a High or a behaviour-changing Medium.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040–0047) unless they break a hard rule.

## Output

Keep it under about 450 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
