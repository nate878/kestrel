# Codex findings: M1 PR 1b, the transaction (#54)

Each round verbatim, then the responses.

## Round 1 (commit efb4267), verbatim

**Verdict — Approve with fixes.** I found no wire-format or decoder defect in PR 1b. The fixes are to test coverage.

Both layouts match the spec’s offsets, widths, and big-endian encoding. Only transfer is accepted, both suite fields require `0x0001`, and every accepted input re-encodes byte for byte. M is 178 or 1,556 bytes and ends with `auth_suite`. The ID hashes M under crypto I1 with role `tx` and the transaction’s own chain ID. Signature, key, and chain validation stay in execution V1–V6. [tx.rs](/home/nate/kestrel-wt/review/crates/protocol/src/tx.rs:93)

The decoder checks `TX_MAX` before reading, uses checked cursor arithmetic and bounded slices, and rejects `u32::MAX` as a payload length before reading the payload. I found no input-driven panic, out-of-bounds read, overflow, or heap allocation. I verified the digest representation against Commonware’s pinned `2a4fd93` source and independently checked both vector IDs, the embedded spending key and sender hash, and all 14 rejection entries against the spec. The hex vectors and expected errors are usable by another implementation. [reader.rs](/home/nate/kestrel-wt/review/crates/protocol/src/reader.rs:21) · [Commonware SHA-256 digest](/home/nate/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/commonware-cryptography-2026.11.0/src/sha256/mod.rs:285)

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | [P3](/home/nate/kestrel-wt/review/docs/spec/protocol.md:117) | The published vector omits the same-M signature pair. | `tx_id_ignores_signature` checks two valid signatures over one M. The two published transfers have different messages and IDs because one carries keys. | Add a second valid signature for one existing transfer and assert identical M and ID. |
| Low | [P2 boundary test](/home/nate/kestrel-wt/review/crates/protocol/src/tx_tests.rs:177) | The tests skip exactly `TX_MAX`. | Both cases exceed the cap. Changing `>` to `>=` would pass them. | Pad a valid transfer to 8,192 bytes and expect `Trailing`. Keep the 8,193-byte `TooLong` case. |
| Low | [protocol_transaction_decode](/home/nate/kestrel-wt/review/fuzz/fuzz_targets/protocol_transaction_decode.rs:7) | CI starts without a checked-in valid seed for either layout. | The target correctly checks for panics and exact re-encoding, but the latter assertion runs only after the input passes every format check. | Seed the corpus with the two decoded vector byte strings. |

**Missing tests**

- Assert zero allocations around `decode` for both valid layouts and the `u32::MAX` payload-length rejection. The spec’s named `lengths_bounded_before_allocation` test covers later block and genesis work.
- Add the exact-`TX_MAX` assertion and the published same-M pair above.

**Anything to simplify**

- Build unsigned transfer fixtures for malformed-input tests. Those tests currently regenerate recovery keys and signatures even though decoding only reads their bytes.
- Keep `Reader` for 1c and 1d. The pinned Commonware codec has checked primitive readers, but the local cursor also supplies the field offset used in truncation errors.

**Unverified.** Rust test, Clippy, fuzz execution, and cryptographic verification of the stored signatures. The read-only filesystem blocked Cargo from building.
## Round 1 responses

Codex approves with fixes and found no wire-format or decoder defect, so there is no High. The Lows are applied without another round (1 of 3 used).

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | Low | The vector lacks a same-M signature pair (P3) | **Applied.** `transfer-second-signature` is `transfer`'s M with a second hedged signature. `vectors_match` asserts that the bytes differ while M and the ID are equal. |
| 2 | Low | No test at exactly `TX_MAX` | **Applied.** `over_tx_max_rejected` pads a transfer to 8,192 bytes and expects `Trailing(4152)`, so changing `>` to `>=` fails it. |
| 3 | Low | The fuzz target starts without a valid seed | **Not applied; flagged to the owner.** `fuzz/corpus/` is gitignored and no target in `fuzz/` checks in seeds. Seeding would be a new mechanism shared by every target, which needs the owner's approval first. Exact re-encoding of accepted inputs is already proved by `vectors_match` and `transfer_round_trips`. |

Missing tests:
- **Zero allocations around `decode`:** deferred to 1c, where P2's named test, `lengths_bounded_before_allocation`, lands with an allocation counter and will cover the transaction decoder too. `decode` returns a type with no heap fields, so it cannot allocate.
- **Exact `TX_MAX` and the same-M pair:** added (findings 1 and 2).

Simplify:
- **Unsigned fixtures:** not applied. The tests take 0.17 s, and signed fixtures keep every rejection one field away from a valid transaction.
- **`Reader`:** kept, as Codex agrees.
