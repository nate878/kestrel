# Codex review: S4 PR 3a, the wallet's proof formats and verifiers

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff, round 1.

**What this change is meant to do:** the first part of S4 PR 3 (proof serving). It builds the two proof formats the wallet verifies and the node will serve, with their verifiers and the published vectors, plus small storage items the owner carried over from PR 2:
- `kestrel-wallet::proof`: `StateProof` (wallet-trust State proof, S1) and `ReceiptProof` (Receipt proof, H1, kinds 0 and 1). Exact decoding within B1, `encode` refusing anything past B1 (so a node checks a response's size by encoding it, storage spec P3), and `verify`.
- `crates/wallet/vectors/state-proof-*.json` and `receipt-proof-*.json`, generated from `kestrel-execution`'s own stores on CW's deterministic runtime; each names its expected outcome by construction.
- `kestrel-execution::history`: `History::proof` checks a request against the retained window before building, and reports CW's `ElementPruned` and `RangeOutOfBounds` as `Error::Unavailable`, answered `expired` ("not available"), never corruption (storage spec P4).
- Tests: the corruption classifier variant by variant; a boundary record with both `Metadata` copies damaged halts; restart reads exactly the 99-block replay bound and halts at 100.

The rest of PR 3 follows in later pull requests: store-side proof inputs and retention (P4, the anchor-during-commit test), then the node's ingress and job limits (P1–P3, P5, P6).

**Commits** on `s4/proof-formats`:
- `966a7f0` (**red**): every new test, with stub `encode`, `decode` and `verify` and the old `History::proof`. 15 tests fail here: all 13 `kestrel-wallet` tests, `history_proof_unavailable_outside_window` and `history_prune_keeps_root_and_proofs`. The classifier, damaged-boundary and replay-bound tests characterize existing behaviour and pass. Check out this commit to verify;
- the next commit: the implementation, docs, and two tightened tests (the kind-1 height guard and the `ElementPruned` mapping, which mutation showed were untested).

**Attached:**
- `CLAUDE.md`, `crates/wallet/README.md`, `crates/execution/README.md`
- `docs/spec/wallet-trust.md` (HeaderV1; State proof; Receipt; Receipt proof; S1; H1; B1; Test plan)
- `docs/spec/storage.md` (Q5, M3, M4, P2–P5, Failure handling, Changelog)
- the diff: `git diff main...s4/proof-formats`

## Owner decisions (do not reopen)

1. The HeaderV1-prefix reader stays in `kestrel-execution` until the protocol spec; the wallet uses it from there, as the single copy.
2. Variable-size QMDB with the pinned codecs; scheme 1 (decision 0024).
3. A request for pruned or out-of-range data gets a "not available" reply and never stops the node; the range is checked against the retained window before building (2026-12-11).

## Check

1. **Formats.** Do `encode` and `decode` match wallet-trust's byte layouts exactly (offsets, widths, big-endian, the kind and anchor-kind bytes, `n u8` and `m u8` counts)? Is any non-canonical encoding accepted (trailing bytes, a body that does not consume exactly `body_len`, an unknown kind, a short header)?
2. **B1.** Is every bound checked before the bytes it governs are read or allocated: the whole input first, then `body_len`, `value_len`, the BMT and MMR counts, `header_len`? Is CW's codec bound for the embedded QMDB proof (`max_digests = 122`) the right one, and are the value bounds 1–4,096?
3. **S1.** Does `StateProof::verify` accept only the requested account, only a `qmdb_root` that scheme 1 binds to the header's `state_root`, and only what CW's `KeyValueProof::verify` or `ExclusionProof::verify` accepts against that root? Both absence forms (span and empty-database `Commit`)?
4. **H1.** Kind 0: only the anchor's own header. Kind 1: `anchor_digest` = the accepted anchor, `mmr_leaves` = its height, a header below it, `inactive_peaks = 0`, `ForwardFold`, leaf = block digest. Then the BMT branch against the header's `receipts_root`. Is anything verified against the wrong root or index?
5. **No panics on untrusted input.** Any `unwrap`, `expect`, `panic!`, indexing or arithmetic that a crafted proof can trip, in Kestrel's code or in the CW verifiers it calls (for example a huge `mmr_leaves` or `bmt_leaf_count`)?
6. **P4.** Is `History::proof`'s window check right against the pinned MMR (`bounds().start`, the requested size, the MMR's size)? Can a valid request in the window be refused, or an out-of-window one reach CW?
7. **Vectors.** Do they cover wallet-trust's S1 list and storage Q5's one-key case? Are the expected outcomes set by construction, not by running the verifier under test?
8. **Simplify.** Is any part larger than needed?

## Rules

- Verify against the attached files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1.
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
