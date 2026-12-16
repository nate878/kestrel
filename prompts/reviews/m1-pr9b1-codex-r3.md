You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** diff, round 3 of 3, the last (safety code: network identity, node start order, signer deletion). M1 PR 9b-1. Decision 0054, D-2 and D-3, and the owner's decisions after 9b-1's rule-3 stop: there is no `--sync` in M1's `kestrel node start`, D2 has one path, and K6's code is deleted. Specs:
- `docs/spec/handshake.md` (I1–I4, B1–B3);
- `docs/spec/network.md` (D1, D2, D4, PS2);
- `docs/spec/consensus.md` (V8);
- `docs/spec/signer.md` (K6 not built).
The spec text used its two rounds; review the code against it.

**Review** `git diff origin/main...HEAD -- crates sim docs/spec/network.md`. Rounds 1 and 2's findings, the owner's rulings (the CLI is Linux-only in Windows CI, decision 0054) and the fixes are in `prompts/reviews/m1-pr9b1-codex-findings.md`: check that each fix holds, and look for anything new. Include `.github/workflows/ci.yml`.

## Check
1. **I1–I3** (`crates/consensus/src/handshake.rs`, `key.rs`):
   - is the verify message exactly `union_unique(namespace, msg)` under ctx(handshake, process chain)?
   - Is it role- and chain-exact, and does it fail closed when the chain is unset?
   - The process chain is a `OnceLock`, and all zeros is refused. Is there a race or a misuse?
   - `HandshakeSigner::sign`'s zero-signature fallback, and `Random`.
2. **B1–B2** (`crates/node/src/net.rs`):
   - is the `lookup` config right for the loopback devnet (`Config::local`, quotas, `max_message`, `CONSENSUS_PEERS` and `+ CLIENT_PEERS`)?
   - Is tracking clients as secondaries at 127.0.0.1:0 what CW expects for accepted-only peers? Check `bypass_ip_check` and the listener's address check.
   - Anything unbounded from network input?
3. **D2's order** (`crates/node/src/run.rs`): stores and chain check, then K1, then the networks, then the engine.
   - Can any path start a network before K1, or use a key K1 did not authorize?
   - Is the copy of the secret (`to_bytes`, then `from_bytes`) handled as the signer README's invariants require?
   - Do the `Stop` mappings make sense?
4. **`node::config`:** parsing `devnet.json` from disk. Any panic, path traversal, or non-loopback address?
5. **Tests:** do these prove what the spec names?
   - `two_nodes_handshake_over_loopback`
   - `k1_runs_before_the_network`
   - `start_refuses_other_genesis`
   - `devnet_config_loopback_only`
   - the I1–I3 unit tests
6. **The K6 deletion:** does anything still need it? Is K5 still fully tested, including UNBOUND?
7. **`kestrel node start`** (`crates/cli`): exit codes and output.

## Rules
- Verify against the repository and the pinned Commonware source. Mark anything you cannot verify as "unverified".
- Do not reopen decision 0054 or the approved specs.

## Output
Keep it under about 400 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | file:line | issue | evidence | smallest fix.
