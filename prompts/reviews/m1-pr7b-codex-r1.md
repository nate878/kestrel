You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 (tests and sim tooling: 1 round). M1 PR 7b, plan `docs/superpowers/plans/2026-12-15-m1-pr7-client-channels.md` Tasks 5–6; decision `docs/decisions/0052-m1-pr7-client-channels.md` (D-1 to D-3 approved by the owner). No production code changes.

**What it does:**
- `sim/src/coded/ingress.rs` (new): the run's ingress network, a second simulated network carrying only the transaction and proof channels, among the members and four client keys (`clients()`), with the run's link profile; `send_to_each` sends a frame to each member once the channel's quota allows it.
- `sim/src/coded/node.rs`, `run.rs`: members take their client channels on the ingress network; the consensus network tracks only the members. `Coded::submit` sends from client 1; the load (`load.rs`) sends from client 0 over the transaction channel instead of calling each member's admission (D-3). `run.rs`'s report moved to `report.rs` and its end-of-run checks to `checks.rs` (pure moves; owner: split `run.rs` when a PR touches it).
- `load.rs`: transfers can carry a tip (for the spare account); `Target` names the member's key.
- Scenarios: `sim/src/scenarios/m1_clients.rs` (`m1_client_cannot_vote` with its control in the same test, `m1_flooded_peer`) and `m1_client_payments.rs` (`m1_replace_by_nonce`, `m1_proof_round_trip`).
- Controls run once (not committed): with BP2's arrival order restored, `m1_replace_by_nonce` fails (the original commits).

**Review** `git diff origin/m1/pr7a-client-channels...HEAD`.

## Check

1. **Does each test prove what its doc comment and the spec line naming it claim?** Network PS1 (`m1_client_cannot_vote`), C1/T6 (`m1_flooded_peer`), T1 and execution BP2 (`m1_replace_by_nonce`), storage P1–P5 and Y6 (`m1_proof_round_trip`). Could one pass with its rule broken? In particular:
   - `m1_client_cannot_vote`: is "no member blocked the client" a sound observation that no frame arrived (`Oracle::blocked`, CW simulated `is_connectable`), and does the control (client tracked in place of member 3) really exercise the same frames?
   - `m1_flooded_peer`: do the floods reach the members at all (simulated bandwidth, sender quota, `max_size`), or could the test pass with nothing delivered? Is "40 of 40 proofs" plausible under the flood?
   - `m1_replace_by_nonce`: can a block landing between the two sends make it pass or fail for the wrong reason? Is the balance delta a sound way to tell which commit?
   - `m1_proof_round_trip`: is `height` (member 0's tip when it saw the nonce move, polled every 5 ms) surely the block holding the first send, and is the receipt's `tx_id` check at bytes 1..33 right (wallet-trust, Receipt)?
2. **D-3:** does sending the load over the ingress network (client 0, paced per member by `send_to_each`) change what T10 measures beyond the client's link? Can pacing at 300 transfers a second fall behind the schedule?
3. **Isolation and determinism:** does the second network, or `Coded::check`'s and the report's moves, change any other scenario's behaviour for a fixed seed beyond the load's new path?
4. A last pass for anything that would let a later regression in the node pass these scenarios.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040–0051, and 0052's D-1 to D-3) unless they break a hard rule.

## Output

Keep it under about 450 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
