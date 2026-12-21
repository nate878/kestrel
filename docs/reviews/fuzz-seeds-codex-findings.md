# Codex findings: fuzz seeds from the published vectors

One round (tooling budget), verbatim, then the responses.

## Round 1 (commit dd0fce1), verbatim

**Verdict: approve with fixes.**

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [fuzz/seed_corpus.py:99](/home/nate/kestrel-wt/review/fuzz/seed_corpus.py:99) | A missing proof-frame payload silently drops a valid seed. | Removing `request` from one successful request and `reply` from one successful reply still completed, with 31 seeds instead of 33. The presence guards at lines 99 and 104 skip those records. | Select successful replies by `expect.status` and successful requests by `expect.query`, then index the required `reply` or `request` field. |
| Low | [fuzz/seed_corpus.py:91](/home/nate/kestrel-wt/review/fuzz/seed_corpus.py:91) | Composite seeds omit cases whose acceptance depends on ZIP-215 cofactoring. | The published mixed-order key, order-8 nonce point, and non-cancelling combination are accepted by Kestrel under the target’s `Vote` context. The four deterministic seeds exercise ordinary signatures. [ed25519-torsion.json](/home/nate/kestrel-wt/review/crates/crypto/vectors/ed25519-torsion.json:21) | Frame the cofactoring-dependent cases marked `kestrel: accept` with the existing helper. |
| Low | [fuzz/seed_corpus.py:114](/home/nate/kestrel-wt/review/fuzz/seed_corpus.py:114) | Block seeds omit the published `max_txs` case, which exercises repeated transaction decoding and vector growth. | I reconstructed the 392-transaction block in memory and matched the published length, SHA-256, and block digest. The current seeds contain zero or one transaction. [protocol-block.json](/home/nate/kestrel-wt/review/crates/protocol/vectors/protocol-block.json:3) | Rebuild the seed from the published recipe and check its SHA-256 before writing it. |
| Low | [fuzz/seed_corpus.py:137](/home/nate/kestrel-wt/review/fuzz/seed_corpus.py:137) | The output directory depends on the caller’s working directory. | Nightly sets `working-directory: fuzz`. Running the script from the repository root with the same target list would write to root-level `corpus/`. | Anchor output at `ROOT / "fuzz" / "corpus"`. |

I checked all 11 targets against the seed bytes and vector tests. Both certificates use prefix `3` for four members and start at finalization byte 35, after three Commonware varints and the 32-byte digest. The composite frames use the target’s role order, 32-byte chain ID, big-endian lengths, and remaining message bytes. The three requests and six replies are valid at the frame layer, including the `invalid`, `expired`, and `busy` statuses.

Read-only checks confirmed failures for a missing vector, an indexed missing key, target mismatches, and an empty seed list. Nightly seeds between build and run, and Git tracks no corpus files. The libFuzzer coverage figures are **unverified** independently.

**Simplify.** Retain the explicit target map and replace the one-line `unhex` wrapper with `unhex = bytes.fromhex`.
## Round 1 responses

Codex approves with fixes. All are applied, and the one-round budget ends the review.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | Medium | A proof frame missing its bytes was skipped, not refused | **Applied.** Requests are chosen by `expect.query` and replies by `expect.status`, then the `request` or `reply` field is indexed, so a missing field fails the step. |
| 2 | Low | Composite seeds skip the cofactoring cases | **Applied.** The six torsion cases Kestrel accepts (crypto N5) are framed under the vote role, with the chain ID taken from the vector's context. The step fails if that context is not the vote role's. Composite seeds: 4 → 10. |
| 3 | Low | No block seed with `MAX_TXS` transactions | **Applied, with one difference.** The seed is built from the recipe: the one-transfer block's transaction 392 times under a 1,536-byte context. It keeps the one-transfer header, because recomputing `tx_root` would mean reimplementing Commonware's BMT in Python, and the decoder never checks roots (execution BV1 does). Only its length is checked against the published 1,046,897 bytes, and the step fails if it differs. Starting coverage: 207 → 213, and 204 from this seed alone. |
| 4 | Low | The output depended on the working directory | **Applied.** It writes to `fuzz/corpus/` under the repository root, from any directory. |

Simplify: `unhex = bytes.fromhex`, applied.

Rules: none added.
