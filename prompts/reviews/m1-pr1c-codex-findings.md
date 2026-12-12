# Codex findings: M1 PR 1c, the header, block and digests (#55)

Each round verbatim, then the responses.

## Round 1 (commit 0724ae9), verbatim

## Verdict

**Approve with fixes.** I found no wire-format or allocation-bound defect in `HeaderM1` or `Block`. The offsets agree with HeaderV1, and the decoder checks the block, header, context, count, and transaction limits before allocation for those fields. `Transaction::decode` consumes the entire framed slice, so a mismatched `tx_len` fails. Accepted protocol bytes re-encode identically. [header.rs](/home/nate/kestrel-wt/review/crates/protocol/src/header.rs:92) · [block.rs](/home/nate/kestrel-wt/review/crates/protocol/src/block.rs:78)

I independently reproduced the empty and one-transfer vector digests and rebuilt the `MAX_TXS` recipe. Its byte length, whole-block SHA-256, block digest, and BMT root all matched. The recipe is usable by another implementation. [protocol-block.json](/home/nate/kestrel-wt/review/crates/protocol/vectors/protocol-block.json:2)

## Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [nightly.yml:46](/home/nate/kestrel-wt/review/.github/workflows/nightly.yml:46), P1 | The nightly fuzz run misses large-block paths. | The shared `-max_len=16456` caps inputs at six minimum-size transactions. This PR supplies no seed corpus, so it also gives the fuzzer no starting point in the accepted-block path. | Apply `BLOCK_MAX + 1` to this target and seed it from the published valid vectors. |
| Low | [context tests:13](/home/nate/kestrel-wt/review/crates/consensus/src/tests/context.rs:13), P1 | The context tests skip the coded parent commitment. | The test uses a plain SHA-256 parent. The existing coded simulation uses Commonware’s `coding::Commitment`, whose decoder also validates the embedded coding configuration. The protocol vectors carry opaque context bytes. | Use a coded commitment fixture for the context round-trip and rejection tests. Include malformed commitment bytes. |
| Low | [block_tests.rs:106](/home/nate/kestrel-wt/review/crates/protocol/src/block_tests.rs:106), P2 | Two exact boundaries are untested. | The `MAX_TXS` fixture is 1,046,897 bytes. `BLOCK_MAX + 1` and `TX_MAX + 1` are tested, while exact `BLOCK_MAX` and exact `TX_MAX` are absent. | Add the two cases below. |

At Commonware `2a4fd93`, `Decode::decode_cfg` rejects leftover bytes, and the varint decoder rejects overlong and overflowing forms. The re-encode comparison adds the byte-identity check P1 requires. Empty context survives protocol framing and fails Simplex context decoding, consistent with genesis carrying no encoded context. The allocation counter measures current-thread allocator calls during the synchronous decoder closure. Fixture construction, assertions, and parallel test threads are outside that measurement. [context.rs](/home/nate/kestrel-wt/review/crates/consensus/src/context.rs:17) · [alloc_count.rs](/home/nate/kestrel-wt/review/crates/protocol/src/alloc_count.rs:9)

## Missing tests

- Round-trip exactly `BLOCK_MAX` bytes using 392 transfers, two with first-send keys, and 459 context bytes.
- Frame a padded transfer at exactly `TX_MAX` and assert the nested `TxError::Trailing`.
- Round-trip a coded Simplex context and reject an invalid embedded coding configuration.

## Anything to simplify

- Keep both header types and share the prefix field reads so the offsets have one source. [header.rs](/home/nate/kestrel-wt/review/crates/protocol/src/header.rs:41)
- Parameterize `canonical_context` over the parent digest and return `simplex::Context<D, ValidatorKey>`. That keeps the coding scheme open and limits the API to Simplex contexts. [context.rs](/home/nate/kestrel-wt/review/crates/consensus/src/context.rs:17)

**Unverified:** Rust test and fuzz execution. The focused Cargo test command stopped when the read-only workspace refused creation of its target directory.
## Round 1 responses

Codex approves with fixes and finds no wire-format or allocation-bound defect, so there is no High. Round 2 checks the reader refactor below.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | Medium | Nightly fuzzing caps block inputs at 16,456 bytes and has no seeds | **Input cap applied; seeds flagged to the owner.** `nightly.yml` gives `protocol_block_decode` a cap of `BLOCK_MAX + 1` (1,048,577), and the comment says why. Seeds would be a new mechanism shared by every target, which the owner has been asked about since 1b (round 1, Low 3). One proposal: the nightly job writes each published vector's valid bytes into the target's corpus before it runs, with no files checked in. |
| 2 | Low | The context tests use a plain SHA-256 parent, not the coded commitment | **Applied.** The tests now use Commonware's `coding::Commitment<_, ReedSolomon<Sha256>, Sha256>`, with `commonware-coding` as a dev-dependency only. A commitment whose coding config has zero shards is refused. |
| 3 | Low | Exact `BLOCK_MAX` and an exact-`TX_MAX` frame are untested | **Applied.** `exact_block_max_round_trips` (390 transfers, two with keys, a 459-byte context: 1,048,576 bytes) and an 8,192-byte frame in `tx_len_must_match_transaction` (`Tx { index: 0, Trailing(5530) }`). |

Simplify:
- **One source for the prefix offsets:** applied. `HeaderM1::read_prefix` is the one statement of the HeaderV1 prefix order, and `Header::decode` and `HeaderM1::decode` both use it. The fixed offsets in `Header::decode` are deleted. The wallet, execution and node header vectors pass unchanged: 264 tests across five crates.
- **Narrow `canonical_context`:** applied. It is now `canonical_context::<D: Digest>(bytes) -> Context<D, ValidatorKey>`, so it takes Simplex contexts only, and the coding scheme stays open.

Rules: none added. One test dependency is added (`commonware-coding`, already in the lockfile).

## Round 2 (commit 1ff6a02), verbatim

**Verdict: approve with fixes.** The shared reader preserves `Header::decode`’s accepted range of 249–1,024 bytes, version check, six extracted fields, and digest over the full input, including any suffix. `HeaderM1` matches the HeaderV1 offsets and reads `context_digest` at byte 249. [header.rs:43](/home/nate/kestrel-wt/review/crates/protocol/src/header.rs:43)

I found no wire-format or allocation-bound defect in `Block::decode`. It checks every limit before allocating for the corresponding field, passes exactly `tx_len` bytes to the transaction decoder, and rejects trailing bytes. Accepted bytes re-encode identically. The allocation counter measures allocator calls on the decoder’s thread during the closure, excluding fixture construction and parallel tests. [block.rs:78](/home/nate/kestrel-wt/review/crates/protocol/src/block.rs:78) · [alloc_count.rs:49](/home/nate/kestrel-wt/review/crates/protocol/src/alloc_count.rs:49)

At Commonware `2a4fd93`, `Copying` borrows the slice, `decode_cfg` rejects leftover bytes, and the varint decoder rejects overlong and overflowing encodings. The coded commitment reader rejects zero shard counts. The narrowed `canonical_context` adds the required byte-for-byte re-encode check. Empty context passes block framing and fails Simplex context decoding, as expected for genesis framing. [context.rs:22](/home/nate/kestrel-wt/review/crates/consensus/src/context.rs:22) · [Commonware codec](/home/nate/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/commonware-codec-2026.11.0/src/codec.rs:339) · [varint.rs](/home/nate/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/commonware-codec-2026.11.0/src/varint.rs:119) · [Commitment reader](/home/nate/kestrel-wt/review/vendor/commonware-consensus/src/types.rs:1120)

## Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [nightly.yml:46](/home/nate/kestrel-wt/review/.github/workflows/nightly.yml:46), P1 | The round-one corpus gap remains open with the owner. | The new `BLOCK_MAX + 1` cap is correct. A fresh CI run supplies no valid seed, so reaching the successful decode path and the large-block paths remains unverified. | Seed this target from the published one-transfer bytes and reconstructed `MAX_TXS` case. |
| Low | [protocol-block.json:2](/home/nate/kestrel-wt/review/crates/protocol/vectors/protocol-block.json:2), P1 | The published vectors omit P1’s context canonicality rejection. | The block vectors use opaque context bytes. The new coded-context unit test covers the rejection in Rust, but another implementation has no published canonical context fixture or malformed counterpart. | Publish the coded context bytes and an overlong-varint mutation as consensus-layer cases. |

The exact `BLOCK_MAX` and `TX_MAX` tests are present. The tests also cover every proper prefix of a keyed-transfer block, lengths past their limits, `u32::MAX` count, both directions of `tx_len` mismatch, and a malformed second transaction. I independently reproduced the empty and one-transfer digests and rebuilt the 1,046,897-byte `MAX_TXS` vector. Its length, whole-block SHA-256, digest, and BMT root matched. [block_tests.rs:124](/home/nate/kestrel-wt/review/crates/protocol/src/block_tests.rs:124) · [protocol-block.json](/home/nate/kestrel-wt/review/crates/protocol/vectors/protocol-block.json)

## Missing tests

- Publish the coded-context P1 cases and use valid block vectors as fuzz seeds, as detailed above.

## Anything to simplify

- Keep both header types and their shared reader. The wallet prefix and the complete M1 header have different length contracts.
- Keep the `D: Digest` parameter and update the PR plan to say it parameterizes the parent digest. [PR plan](/home/nate/kestrel-wt/review/docs/superpowers/plans/2026-12-12-m1-pr1-protocol-crate.md:75)

**Unverified:** Rust test, Clippy, and fuzz execution. The read-only checkout prevented Cargo from creating build output. Formatting and diff whitespace checks passed, and Cargo listed the new fuzz target.
## Round 2 responses

Codex confirms that `Header::decode` still reads exactly what it did, that the block decoder has no wire-format or allocation-bound defect, and that the context check is sound at the pin. There is no High, so the Low is applied without a third round (2 of 3 used).

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | Medium | No valid seed for the block fuzz target | **Waits for the owner**, as in round 1 and 1b: seeding is a new mechanism shared by every target. The input cap from round 1 holds. |
| 2 | Low | No published vector for P1's context canonicality | **Applied.** `crates/consensus/vectors/block-context.json` holds the coded context (1,449 bytes) and five refusals, each with its error: an overlong varint, a trailing byte, a cut, no bytes, and zero shards. `context_vector_matches` checks it. |

Simplify: both header types and their shared reader are kept, as Codex agrees. The plan now says that `canonical_context` is generic over the parent digest.
