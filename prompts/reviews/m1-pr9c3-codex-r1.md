You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** diff, round 1 of 1 (owner: one round, minimum overhead). M1 PR 9c-3, plan `docs/superpowers/plans/2026-12-15-m1-pr9-wallet-cli-and-devnet.md` Task 12; decision 0054 (D-4, D-6, and "Owner rulings on 9c-3 (2026-12-16)"). Spec: `docs/spec/wallet-trust.md` A1, B2, E4, S1, H1–H4, P1–P3, W2–W4, X1a–X1e.

**Review** `git diff origin/m1/pr9c2-wallet-keys...HEAD`. The base branch is reviewed separately; ignore its changes.

## Check
1. **Nothing unverified shown as verified (A1, P1, H2, H3).** `crates/cli/src/session.rs`, `account.rs`, `send.rs`: is every balance and every "✓" resting on E4 and a state or receipt proof checked against that anchor? Is a node whose data fails never asked again in the command? Does `send` save the proof (W2 commit) before printing `✓ Finalized`? Can a reply for another request, another node or another receipt be taken as this one's?
2. **Commit before show (W2).** `balance` and `send` commit the anchor and balance before output. `history` re-verifies each saved proof offline from the genesis anchor; a failure stops as corruption.
3. **The address in clear (W4 key 2, `crates/wallet/src/keys.rs`).** Same syncs as the sealed record; exactly keys 1 and 2 accepted; `open` refuses an address the seeds do not derive. Any way a tampered key 2 makes `send` sign for, or show, another account?
4. **The devnet path (X1a–X1e, `devnet_trust.rs`, `chain.rs`, `devnet_cmd.rs`, `output.rs`).** Selector read once; the marker refused; the client-key lock held for the whole command; every output labelled; no reading or writing of the selector without the `devnet` feature. CI's `release_has_no_devnet` and the smoke's wallet steps (`.github/workflows/ci.yml`, `scripts/devnet-smoke.sh`): do they test what they claim?
5. **Bounds (B2, network input).** Every frame charged before decoding; no unbounded loop, queue or allocation from a node's replies; `send`'s waits bounded.
6. **Panics.** No `unwrap`, `expect`, `panic!` or indexing panic reachable from network or disk input in Kestrel's own code.
7. **Tests.** Does each prove its rule (fail with the rule removed)?

## Rules
- Verify against the code, the spec and pinned Commonware. Mark anything you cannot verify as "unverified".
- Do not reopen decision 0054's approved choices or the owner's 9c-3 rulings (amount format; address in clear; P3's re-check and incoming payments in M2; no `--trust-node` or `--verbose` in M1).
- Known and accepted: nodes keep no account index, so `history` lists sent payments only.

## Output
Keep it under about 500 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | file:line | issue | evidence | smallest fix.
