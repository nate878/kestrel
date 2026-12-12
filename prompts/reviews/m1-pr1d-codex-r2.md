You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff (round 2 of at most 3).

**What this change is meant to do:** M1 PR 1d adds the genesis body to `kestrel-protocol`: `Genesis` decode and encode, and `chain_id`. It checks the body items of `docs/spec/protocol.md` P5 and P2's `account_count` bound:
- version 1 and L = 2⁶³;
- epoch 0's committee record with `activation_height` 1 and 4 to 127 members, and one payout per member;
- at most 512 accounts, refused before anything is allocated, in strictly ascending address order, with balances summing within a u64;
- keys that hash to their account (crypto A1).

By the owner's decision (plan D-2), the record's member checks (consensus W1), the genesis header, its coding commitment, the genesis block and P5's full vector are M1 PR 2's, not this change's. It also adds `Address::wallet_account_from_fingerprint` to `kestrel-crypto`, which `wallet_account` now calls, and shares the keys layout between the transaction and genesis decoders.

**Context:** round 1 and its responses are in `prompts/reviews/m1-pr1d-codex-findings.md`; check that each fix holds, above all the `key-invalid` case and that the key suite is now checked before the shared keys reader in both decoders. **Review** `git diff m1/pr1c-block...HEAD` (the base is PR 1c, under review separately). Read `docs/spec/protocol.md` (Genesis, Limits, P2, P5), `docs/spec/wallet-trust.md` (committee record, E3), `docs/spec/crypto.md` (A1, "Key fingerprint and address") and `docs/spec/consensus.md` W1 for context.

## Check

1. **Correctness against the spec.** Does `Genesis::decode` and `encode` implement the genesis table byte for byte, and P5's body items exactly, no more and no less? Is `chain_id` `H("KESTREL-CHAIN-ID", genesis body)` over exactly the bytes decoded? Is `wallet_account_from_fingerprint` A1 exactly, with `wallet_account` unchanged in output? Is anything accepted that should be refused, or refused that the spec allows?
2. **Safety.** Can any input panic, overflow or allocate without a bound? Is `account_count` refused before any allocation, as `account_count_bounded_before_allocation` claims? Is the balance sum checked arithmetic? Is the split with W1 and PR 2 safe, so that nothing here lets a record that W1 would refuse through to a place that trusts it?
3. **Failure paths.** Truncation at every offset, a missing payout, equal and descending accounts, overflow at the last account, `keys_flag` 2, a wrong suite, an invalid composite key, keys of another account, trailing bytes.
4. **Tests.** Do the tests and `vectors/protocol-genesis.json` prove P5's body items and P2's `account_count` (one rejection per item)? Are the vector's rejections, published as edits to a small body, usable by another implementation? Is the fuzz target `protocol_genesis_decode` right?
5. **Simplicity.** Is anything more complex than it needs to be, duplicated, or abstracted without two real uses?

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
