You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** diff, round 1 of 1 (tooling and tests: the devnet). M1 PR 9b-2, stacked on 9b-1 (`origin/m1/pr9b1-transport`). Plan `docs/superpowers/plans/2026-12-15-m1-pr9-wallet-cli-and-devnet.md`, Tasks 7–8; decision 0054. Specs: `docs/spec/network.md` (C2, D1, D2, D3, T1), `docs/spec/signer.md` (K7, K8).

**Review** `git diff origin/m1/pr9b1-transport...HEAD`.

## Check
1. **`kestrel devnet init`** (`crates/cli/src/devnet.rs`): D1 and D2's provisioning order (provision, genesis from the exported keys, bind, stores), each node in its own runtime and thread.
   - Can an interrupted or failed init leave anything a node would start from? Does the staging directory's handling hold (removed by the next init, renamed last)?
   - Is any secret printed, logged or written outside its owner-only file? Are client keys drawn fresh and zeroized?
   - Is the genesis right: committee record, payouts, the test phrase's accounts, time?
   - Any `unwrap`, `expect` or `panic!` on a path from disk input?
2. **The load client** (`crates/cli/src/load.rs`): is everything from the network bounded (outstanding requests, tips, frames)? Is `recent` always a block every live node holds (execution V2)? Does it follow T1 (one at a time until the keys commit; replacing by nonce)?
3. **The flood client** (`crates/cli/src/flood.rs`) and `scripts/devnet-smoke.sh` step 4: does it exercise C2's bound as the spec's `devnet_smoke` clause says? Is the RSS bound meaningful?
4. **`node::net::client`**: the client's own peer set and listener; anything a node would do differently for it?
5. **`kestrel-wallet::tx`** and the sim's use of it: is the transaction byte-identical to the sim's old builder?
6. **`scripts/devnet.sh`, `scripts/devnet-smoke.sh` and the CI job `devnet_smoke`**: D3's behaviour; are the checks sound (no false pass from stale log lines, killed processes, race on PIDs)? Does every process stop on exit?
7. **Tests:** `devnet_init_admits_w1_sizes`, `interrupted_init_leaves_nothing`, `init_provisions_then_binds`, `init_draws_fresh_identities`: do they prove what D1 names?

## Rules
- Verify against the repository and the pinned Commonware source. Mark anything you cannot verify as "unverified".
- Do not reopen decision 0054 or the approved specs.

## Output
Keep it under about 400 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | file:line | issue | evidence | smallest fix.
