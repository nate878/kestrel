You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff (round 1 of at most 3).

**What this change is meant to do:** M1 PR 1b adds the transaction format to `kestrel-protocol`: the decoder and encoder for the transfer layout, its message M and its ID, exactly as `docs/spec/protocol.md` (Transaction, Limits, P1–P3) says. The decoder must accept only that layout and allocate nothing for network input. Signature, key and chain checks are the execution spec's V1–V6, not this crate's.

**Review** `git diff m1/pr1-protocol...HEAD` (the base is PR 1a, a pure move of the header reader, receipt leaf and scheme 1). Read `docs/spec/protocol.md`, `docs/spec/crypto.md` (I1, A1, C1–C3) and `docs/spec/execution.md` V1–V6 for context. Do not review PR 1a's move.

## Check

1. **Correctness against the spec.** Do `Transaction::decode`, `encode`, `message` and `id` implement the Transaction table byte for byte (offsets, widths, big-endian), the `tx_type` table (only transfer accepted; `0x0000` and every reserved type refused), `keys_flag`, `payload_len`, both suites, the sizes 2,662 and 4,040, and `TX_MAX`? Is M exactly every byte before `signature` (so it includes `auth_suite`)? Is the ID crypto I1 with role `tx` and this transaction's `chain_id`? Does anything accepted fail to re-encode to the same bytes?
2. **Safety.** Can any input panic, read out of bounds, overflow or allocate in the decoder (`reader.rs`, `tx.rs`)? Does the ID ever depend on signature bytes? Is anything here that belongs in execution's V rules, or missing from here that P1 requires?
3. **Failure paths.** Truncation at every offset, trailing bytes, `keys_flag` 2–255, suite values, a `payload_len` of `u32::MAX`, inputs at and over `TX_MAX`.
4. **Tests.** Do the tests and `vectors/protocol-transaction.json` prove P1–P3 as the spec's "Proved by" lines name them? Is the vector usable by another implementation (hex bytes, IDs, keys, errors)? Is the fuzz target `protocol_transaction_decode` right?
5. **Simplicity.** Is anything more complex than it needs to be, duplicated, or abstracted without two real uses? (`Reader` is meant to be shared by 1c's block decoder and 1d's genesis decoder.)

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
