# Codex review: S2 crypto code (diff mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff

**What this change is meant to do:** Implement spike S2 in `kestrel-crypto` exactly as `docs/spec/crypto.md` says: contexts, the RFC 10073 composite with deterministic signing and canonical decoding, message-hash IDs, SLH-DSA-SHA2-128s, BIP-39/PBKDF2/HKDF derivation, and the differential tests against libcrux and aws-lc-rs. Review the four stacked pull requests as one diff, `git diff spike/s2-crypto...spike/s2-difftest`. Check especially: whether any verify path can accept what the spec rejects (N1–N4) or reject what it accepts; whether the differential harness compares the production paths and cannot hide a disagreement; the vector drift checks; zeroization of every secret type; and no `unwrap`, `expect` or `panic!` reachable from input.

**Attached:**
- `CLAUDE.md`
- the spec pages this touches: `docs/spec/crypto.md`, `docs/decisions/0021-crypto-spec-choices.md`, `docs/spec/signer.md` (context layout, D1, D4, KEY record)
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
