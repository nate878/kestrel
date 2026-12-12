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
