You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff (round 2 of at most 3).

**What this change is meant to do:** M1 PR 1c adds to `kestrel-protocol` M1's whole header (`HeaderM1`, 281 bytes), the block (`Block` decode, encode and digest), `tx_root`, `context_digest` and the limits `BLOCK_MAX`, `CONTEXT_MAX` and `MAX_TXS`, exactly as `docs/spec/protocol.md` (Header, Block, Limits, P1, P2, P4) says. It adds to `kestrel-consensus` `canonical_context`, which decodes a block's context with Commonware's codec and refuses it unless it re-encodes to its own bytes (P1). Block validity, that is, whether the header's roots and `context_digest` match the body, is execution's BV1 and is not in this change.

**Context:** round 1 and its responses are in `prompts/reviews/m1-pr1c-codex-findings.md`; check that each fix holds, above all that `Header::decode`, now built on `HeaderM1::read_prefix`, reads exactly what it read before. **Review** `git diff origin/main...HEAD`. Read `docs/spec/protocol.md`, `docs/spec/wallet-trust.md` (HeaderV1) and `docs/spec/execution.md` BV1 for context. `tx.rs` and `reader.rs` were reviewed in PR 1b; review only their use here.

## Check

1. **Correctness against the spec.** Does `HeaderM1` encode and decode the HeaderV1 table plus `context_digest` byte for byte, consistently with the existing `Header::decode`? Does `Block` implement the block layout exactly, with every limit (`BLOCK_MAX`, header 281, `CONTEXT_MAX`, `MAX_TXS` from the spec's formula, `TX_MAX`), a framed `tx_len` that must equal the transaction's own length, and no trailing bytes? Are `tx_root` (Commonware BMT over `H("KESTREL-TX-BYTES", exact bytes)`, in order) and `context_digest` as P4 says? Does anything accepted fail to re-encode to the same bytes?
2. **Safety (P2 and the hard rule on network input).** Is every length checked before anything is allocated for it? Can any input panic, overflow or allocate without a bound? Is the thread-local allocation counter in `alloc_count.rs` sound as a test (does it count the decoder's allocations, and only those)? Is `canonical_context` a sound canonicality check with Commonware's codec at the pin (trailing bytes, varints)?
3. **Failure paths.** Truncation at every offset, each length at and past its limit, `tx_count` of 2³² − 1, a mismatched `tx_len`, a malformed transaction at index > 0, an empty context.
4. **Tests.** Do the tests, `vectors/protocol-block.json` and the fuzz target `protocol_block_decode` prove P1, P2 and P4 as the spec's "Proved by" lines name them? Is the vector usable by another implementation (the MAX_TXS block is described, not stored)?
5. **Simplicity.** Is anything more complex than it needs to be, duplicated (for example `HeaderM1` beside `Header`), or abstracted without two real uses (`canonical_context` is generic over the context type because no spec pins the coding scheme yet)?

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
