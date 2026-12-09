# Codex re-check: S2 crypto spec and code, after round 1

You are re-checking one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff (spec and code together, one pass)

Your round-1 reviews are attached: `prompts/reviews/crypto-spec-codex-findings.md` (spec, PR #9 at `041301d`) and `prompts/reviews/crypto-s2-code-codex-findings.md` (code, `041301d...fe4b284`). This change answers both. The stack is six pull requests, reviewed as one:

| PR | Branch | Concern |
| --- | --- | --- |
| #9 | `spike/s2-crypto` | the spec, decision 0021, and the address size in the design, signer and wallet-trust specs |
| #10 | `spike/s2-composite` | composite, contexts, key purposes, `ed25519-dalek` signing, hedged ML-DSA, `tests/secret_cleanup.rs` |
| #11 | `spike/s2-ids-slh` | IDs, `vote_kind_separation`, SLH-DSA key purposes |
| #12 | `spike/s2-kdf` | phrase bounds, inactive networks, KDF domain separation, cleanup on error |
| #13 | `spike/s2-difftest` | differential positive controls, explicit libcrux backends, exact N5 verdicts, nightly release job |
| new | `spike/s2-address` | fingerprints and addresses (A1–A3) with `bech32` 0.12.0 |

## Owner decisions (do not reopen)

1. Transactions use hedged ML-DSA, the FIPS 204 default; votes stay deterministic because Commonware requires it. Claude applied hedging to `payment-request` and `handshake` too: check that reading, but do not reopen the decision itself.
2. Kestrel keeps ZIP-215 torsion acceptance, with no extra check on R or A.
3. Addresses: a 32-byte hash, `k1` + type character + Bech32m.
4. No stack scrubbing: compiler copies of secrets are an accepted risk (Z1).

## Check

1. **Every round-1 finding.** For each row of both findings files: fixed, partly fixed or not fixed, with file:line evidence. Pay most attention to:
   - Ed25519 zeroization: `ed25519-dalek` signs, `ed25519-consensus` alone verifies, and the signatures are byte-identical (`dalek_signatures_match_ed25519_consensus`); is there any path where dalek verifies or where a secret outlives its owner?
   - C4: is the vote message exactly Commonware's `union_unique(namespace ‖ suffix, subject)` against the pinned source?
   - D5: can the harness still pass while an honest signature is rejected or a disagreement is filtered?
   - N5: are the classes (a)–(c) right, and do the vectors pin each reference's exact verdict?
2. **The new address code** (`crates/crypto/src/address.rs`) against A1–A2: can `decode` accept any string other than the one `encode` gives?
3. **New mechanisms and dependencies.** Each was needed by a finding or an owner decision; say if any is larger than it needs to be: `ed25519-dalek` 3.0.0, `getrandom` 0.4 (hedged signing), `bech32` 0.12.0, key purposes (`CompositePurpose`, `SlhPurpose`), `Suite::from_id`, `Network::from_id`, the scanning test allocator, the x86_64-only `simd256` dev-dependency feature of `libcrux-ml-dsa`.
4. **Hard rules.** Does anything weaken a hard rule in `CLAUDE.md`, or leave an `unwrap`, `expect` or `panic!` reachable from input?

## Rules

- Verify against the attached files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1.

**Attached:**
- `CLAUDE.md` and `crates/crypto/CLAUDE.md`;
- both round-1 findings files;
- `docs/spec/crypto.md` and `docs/decisions/0021-crypto-spec-choices.md`;
- the spec diff: `git diff 041301d spike/s2-crypto -- docs/`;
- the code diff since round 1: `git diff fe4b284 spike/s2-address -- crates/ fuzz/ .github/ supply-chain/ Cargo.toml`;
- the full code, for context: `git diff spike/s2-crypto...spike/s2-address -- crates/`.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. Round-1 findings: one line each, fixed / partly / not fixed, with evidence.
3. A findings table for anything new: severity | file:line or spec rule | issue | evidence | smallest fix.
4. Missing tests: one line each.
5. Anything to simplify: one line each.
