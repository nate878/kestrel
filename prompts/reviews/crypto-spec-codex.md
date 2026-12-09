# Codex review: crypto spec (spec mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** spec

**What this change is meant to do:** Define the crypto spec for spike S2: the suite registry, the signature context for every role, the RFC 10073 MLDSA44-Ed25519-SHA512 composite with deterministic ML-DSA, canonical decoding of both halves and public keys, message-hash IDs, standalone SLH-DSA-SHA2-128s for offline keys, BIP-39 → PBKDF2 → HKDF key derivation, secret handling, and the differential tests against aws-lc-rs and libcrux. Check especially: M1/M3 against RFC 10073 §3.2–3.3 and §4; the canonical-decoding rules N1–N4 against FIPS 204 Algorithms 21 and 27 and RFC 8032; the ZIP-215 difference N5 and decision 0021; the ID preimage I1; the KDF info layout K3; and whether D1–D5 can actually meet the pass bar.

**Attached:**
- `CLAUDE.md`
- the spec pages this touches: `docs/spec/crypto.md` (new); `docs/decisions/0021-crypto-spec-choices.md` (new); `docs/decisions/0003` and `0009`; `docs/spec/signer.md` (context layout, D1, D4, KEY record); `docs/spec/wallet-trust.md` (offline-key context table); `docs/spec/consensus.md`; `docs/design/kestrel-testnet-plan.md` section Cryptography
- spec mode: the full spec draft
- diff mode: the diff, from `git diff main...HEAD`

## Check

1. **Correctness against the spec.** In diff mode, does the code do exactly what the spec says, no more and no less? In spec mode, is every rule precise, testable and complete?
2. **Safety.** Does anything weaken a hard rule in `CLAUDE.md`? Pay most attention to:
   - signing durability;
   - quorum;
   - finalizing only executed and stored blocks;
   - signature formats;
   - determinism;
   - corruption handling;
   - bounds on network input.
3. **Failure paths.** Check crash at each write, malformed input, timeouts, resource exhaustion, and differences between Linux and Windows.
4. **Tests.** Does every safety rule touched have a failing-first test, vector or model case? Is anything untested that should be?
5. **Simplicity.** Is anything more complex than it needs to be, or duplicated, or abstracted without two real uses?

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
