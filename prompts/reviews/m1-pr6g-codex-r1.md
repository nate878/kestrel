You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 (signer safety: up to 3 rounds if a High appears). M1 PR 6g, plan `docs/superpowers/plans/2026-12-14-m1-pr6-node.md` Task 9; decision `docs/decisions/0051-m1-pr6g-signer-in-sim.md`. Tests, sim tooling and docs. The only non-test production change: none (`crates/node/src/store.rs` makes its test module `pub(crate)`).

**What it does:**
- Every coded sim member now votes through its signer record. Provisioning writes the member's committee key with K6's own `new_key`, whose random bytes come from a queue in the member's namespace (`sim/src/coded/ns.rs` `Member::draw`, `sim/src/coded/node.rs` `provision_record`).
- Record crash points in the member's storage namespace (`sim/src/coded/crash.rs`, `ns.rs` `HeldBlob`): the n-th durable operation on partition `signer` (a `WriteOptions::SYNC` write or a `sync`) halts the member before or after it, keeping the copy's writes in flight.
- Scenarios `sim/src/scenarios/m1_signer.rs`; P1 at the record's flush points `sim/src/scenarios/s5_power_loss/record.rs`; node tests `record_write_failure_stops_the_node` and `store_failure_stops_the_node` (`crates/node/src/start_tests.rs`).
- Controls run once (not committed): with K1 step 6 disabled, `journaled_vote_then_lost_journal_retires` fails ("the key starts again") and `k1_step6_interrupted_at_each_sync` fails; with the record's two-copy check disabled, `retire_on_lost_signer_record_after_voting` fails.

**Review** `git diff origin/m1/pr6f-scenarios...HEAD`.

## Check

1. **Does each test prove what its doc comment and the spec line naming it claim?** `docs/spec/signer.md` K1 (step 6), K2, K3, K5, K6, P1; `docs/spec/network.md` D2; decision 0046. Could a test pass while its rule is broken?
   - Is a halt at a storage operation in `Ns` an exact model of "a crash before or after a record sync", given CW `Metadata::sync` (`commonware-storage` `src/metadata/storage.rs` `write_next_version`: in-place `SYNC` writes, rewrites, shrinking rewrites with `resize` then `sync`)? Is any record sync not seen, or seen twice?
   - P1's tears (`record.rs` `cut_power`): built from the durable image plus the halted operation's writes. Is the expected outcome table (K3 votes; K5 retired; K6 `Missing` until its first sync landed, then votes) what the spec's record rules require, and could a mixed record pass?
   - `journaled_vote_then_lost_journal_retires`: does `start_only` (start without the engine) faithfully stand for decision 0046's "restarts, then stops before voting again"?
   - `damaged_journal_stays_stopped`: is a raw item that fails to decode a fair "journal CW cannot replay" (J4)? Is "the damage survives two failed replays" a sound stand-in for "every restart stops again" (decision 0051, D-4)?
   - `store_failure_stops_the_node` standing in for a failed prune (D-3).
2. **D-2's queued draw:** can the queue leak bytes into any other draw (it is shared by all the member's contexts, across restarts)? Is the key the record holds checked?
3. **Isolation and determinism:** do the `Ns` changes (crash point, draw, the `Member` bundle) change behaviour for scenarios that never arm them? Anything nondeterministic for a fixed seed?
4. A last pass for a High or a behaviour-changing Medium, including the provisioning note for PR 9 in decision 0051.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040–0050) unless they break a hard rule.

## Output

Keep it under about 450 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
