# Codex review: handshake spec (spec mode)


You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`; this spec moves the pin to a later release). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** spec

**What this change is meant to do:** Define the S3 validator handshake: Commonware's SAKE V1 and CUPS V1, adopted as shipped from the first release with SAKE's `Kem` trait (CW #6030, #6031), with a hybrid X25519 + ML-KEM-768 KEM (RFC 10024 layout, concatenated secrets) and the composite key as identity under role `handshake`, and chain ID, version and suite bound into the transcript. Check especially: whether S2's binding claim holds for SAKE V1's transcript (CW `main` `e8bfa4c`, `cryptography/src/handshake/sake/protocol.rs`); K1's combiner against NIST SP 800-227 and CW issue #5905; I1–I3 (the process-wide chain ID); D1–D3 (no fallback or downgrade path); N1–N2 against the hard rule on network input; and decision 0023 (deterministic handshake signatures, with the small `kestrel-crypto` change in this PR; WSL2 mirrored networking). Attach `docs/decisions/0023-handshake-spec-choices.md` and the diff of `crates/crypto/src/composite.rs`.

**Attached:**
- `CLAUDE.md`
- the spec pages this touches: `docs/spec/handshake.md` (new); `docs/spec/consensus.md` (V8, O-C4, F1); `docs/spec/crypto.md` (signature context, M1, M3, C2); `docs/spec/signer.md` (D2, R4); `docs/decisions/0008` and `0021`; `docs/design/kestrel-testnet-plan.md` sections Cryptography and Networking
- Commonware `main` at `e8bfa4c`: `cryptography/src/handshake/sake/`, `cryptography/src/lib.rs`, `cryptography/src/x25519.rs`, `cryptography/ml-kem/src/lib.rs`, `stream/src/sake/`, `p2p/src/authenticated/lookup/`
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
