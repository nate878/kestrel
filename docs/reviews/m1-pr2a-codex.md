You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff (round 1 of at most 3).

**What this change is meant to do:** M1 PR 2a, the first of five PRs in `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md` (approved by the owner, with decisions D-3, D-4 and D-5).
- `kestrel-execution`'s `ledger::records` reads and writes the balance leaf and the key record exactly (execution spec A1). Any disagreement between them is corruption.
- `genesis` admits the genesis committee for consensus (consensus W1, protocol P5), builds the genesis state (execution spec, Genesis state) and builds the genesis header (protocol spec, Genesis).
- `Store::create` now takes the genesis. The old executed-block form is `Store::create_executed`, for S4's synthetic genesis sets (D-3).
- `kestrel-protocol` reads the record's members and hashes the record.
- CI job `release_has_no_test_utils` is D-3's guard: no release package may resolve execution's `test-utils`.

**Review** `git diff origin/main...HEAD`. Read:
- `docs/spec/execution.md` (Definitions, State and formats, A1);
- `docs/spec/protocol.md` (Genesis, P5, P6);
- `docs/spec/consensus.md` W1;
- `docs/spec/wallet-trust.md` (committee record, Header fields `next_committee`);
- the plan's PR 2a section and its owner decisions.

## Check

1. **Correctness against the spec.**
   - The balance leaf and key record, byte for byte.
   - Every A1 corruption case, and nothing more.
   - The genesis state: nonce 0, key records, zero leaves for absent payouts, and a payout that is an account keeping its leaf.
   - Every field of the genesis header, including the empty BMT roots, the zero-leaf history root and `next_committee`.
   - The W1 admission path from the record's bytes.
   - Is anything accepted that should be refused, or refused that the spec allows?
2. **Safety.**
   - Can stored or genesis input panic or allocate without a bound?
   - Is any corruption treated as missing data?
   - Does `Store::create` write anything before it refuses a genesis?
   - Does the CI guard really catch `test-utils` in a release build of `kestrel-node` or `kestrel-cli`, including through workspace feature unification?
3. **Failure paths:** each `RecordError` and `GenesisError`, a member with another suite or a bad key, and a W1 failure.
4. **Tests:** do `balance_leaf_roundtrip`, `malformed_record_is_corruption`, `genesis_state`, `genesis_header_fields`, `genesis_committee_must_pass_w1` and `record_members_and_hash` prove their rules?
5. **Simplicity:** is anything duplicated, or more complex than it needs to be? Is the `create` / `create_executed` split the smallest that serves D-3?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
