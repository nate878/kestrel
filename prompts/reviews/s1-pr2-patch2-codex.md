# Codex review: S1 PR 2, Patch 2 weighted post-quantum certificate scheme (diff mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff

**What this change is meant to do:** S1 pull request 2 of 5, stacked on PR 1 (vendored crate). It adds Patches 1 and 2 to `kestrel-consensus` as new code; no upstream file changes. `committee.rs` checks wallet-trust E3 records and admits consensus committees under W1, and computes Q (W2). `key.rs` wraps the composite key and signature as Commonware `PublicKey` and `Signature`, with an identity `verify` that always fails (V8). `certificate.rs` is the certificate codec (V7). `scheme.rs` holds `CommitteeVerifier` (Commonware `certificate::Verifier`, the weighted V5 check, used by wallets too) and `Scheme` (`certificate::Scheme` from an `AdmittedCommittee`; V2 signing, V4, V6). It adds vectors under `crates/consensus/vectors/` and two fuzz targets. The first commit is the red state: the same tests against `todo!()` bodies. Check especially:
- that no acceptance path counts seats (W4): `verify_certificate` checks bitmap length, k, weight ≥ Q, then every signature, in that order (V5), and `Scheme` only delegates to `CommitteeVerifier` (V1);
- W1 arithmetic: every sum and product in u128, and `committee_cap_near_u64_max` catches u64 wrapping;
- that `Scheme` cannot be built from a committee that breaks W1, or with a key that is not `ValidatorConsensus`, and that a non-member never signs (V2);
- that the signed message is exactly C4's M under ctx(`vote`, chain_id), deterministic, and that a vote's ID never covers signature bytes (V11);
- decoding bounds: `bit_count` > n and k > n rejected before allocating, trailing bits, k ≠ popcount, k = 0 (V7), and that `ValidatorKey` decoding is canonical;
- `assemble`: unknown and duplicate signers, sorting, weight ≥ Q; its `InsufficientAttestations` error reports seat numbers (2f + 1, count) because CW's error type carries u32 counts. Under W1 these are equivalent to the weight decision (W3); the check itself is by weight;
- that `sign` returns `None` if composite signing fails, failing closed (V2 names only the non-member case);
- the committee input is decoded members (`Vec<Member>`), because the record's byte codec belongs to the protocol crate, which is not built yet;
- the W3 test for 100,000 random committees checks extremes (the 2f heaviest are below Q, the 2f + 1 lightest reach Q, the f + 1 lightest weigh at least W/3), which is exact for every subset because weights are positive. n ∈ {4, 7} is checked over every subset;
- the test vectors publish deterministic test-only secret keys, as the crypto vectors do.

**Attached:**
- `CLAUDE.md`, `crates/consensus/CLAUDE.md`
- the spec pages this touches: `docs/spec/consensus.md` ("Simplex namespace", "Committee", "Keys and signatures", "Vote message", "Certificate"; rules W1–W6, V1–V11); `docs/spec/crypto.md` C4, I1, N1–N4; `docs/spec/wallet-trust.md` E2, E3
- the diff, from `git diff spike/s1-vendor...HEAD -- . ':!crates/consensus/vectors' ':!fuzz/Cargo.lock' ':!Cargo.lock'` (vectors are generated and checked by `vectors_match_code` and `vectors_check_from_files`)
- the test results from the pull request description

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
