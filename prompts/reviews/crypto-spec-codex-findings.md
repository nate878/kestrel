# Codex findings: crypto spec (PR #9)

## Round 1

Reviewed head `041301d`. Saved verbatim.

Kestrel S2 — Independent crypto specification review

PR: #9 — spike/s2-crypto⁠￼ Reviewed head: 041301d89e0cf3476b97e217db12677a70742a0d Commonware: 2a4fd93 Mode: Specification review

1. Verdict

REJECT — revision required

The underlying cryptographic design is sound in principle. The composite construction, deterministic ML-DSA, standalone SLH-DSA and key derivation do not require architectural replacement.

However, the specification does not completely preserve Commonware’s vote-kind domain separation, and its differential testing contract is insufficiently precise to establish the claimed acceptance guarantees.

Do not merge the specification as written. The required corrections are relatively small and do not require new cryptography, different signature algorithms or changes to quorum rules.

2. Findings

All crypto.md references point to the reviewed specification⁠￼.

Severity	File / rule	Issue	Evidence	Smallest fix
High	C1, I1; signer.md:61–69	Vote-kind domain separation is underspecified.	Commonware explicitly separates notarize, nullify and finalize. Kestrel defines only one vote context without specifying how these distinctions are preserved. This affects finalization authorization.	Specify the exact signed-message mapping that preserves all three Commonware domains. Use it consistently for verification and IDs.
Medium	N5; decision 0021	The torsion analysis is incomplete.	N1 rejects small-order public keys but permits mixed-order keys. Rejecting torsion in R alone does not establish equivalence with cofactorless verification.	Correct the security argument. Keep ZIP-215, but classify both public-key and signature-point differences.
Medium	D1–D5	Reference acceptance policies are not fully defined.	Raw reference verifiers need not enforce Kestrel’s additional canonicality and public-key restrictions.	Specify reference preprocessing, expected differences and their exact classification. Never silently discard disagreements.
Medium	D1–D5	Reference dependency versions are unspecified.	Libcrux has previously had defects in norm checking and hint decoding, precisely the areas S2 tests. rustsec.org+1	Pin patched reference versions and record backend features in the results.
Medium	Z1–Z2	Secret-handling requirements exceed their proposed evidence.	Redacted debugging and static analysis do not prove that all temporary buffers, upstream copies and error paths are zeroized.	Define the actual zeroization guarantee, enable upstream zeroization features and document limitations.
Low	C1–C2	Reserved role and suite handling is ambiguous.	The table includes unimplemented roles and reserved suite 0x0002. Suite compatibility alone also does not enforce key-specific role restrictions.	Explicitly reject reserved entries and enforce key-purpose restrictions at the signing boundary.
Low	K1–K3	Input-resource and network-version handling need clarification.	Phrase length is not bounded before normalization; mainnet’s identifier is reserved but its rejection is unspecified.	Bound input before allocation and explicitly reject inactive network identifiers.
Low	H2	Signature mutation guarantee is overstated.	Cryptographic rejection is a security property, not mathematical proof that every conceivable mutation fails.	State the actual verification requirement and sampled-test guarantee.

Standards verification

M1/M3 — Correct

RFC 10073’s message representative, label, SHA-512 prehash, component context, concatenation order and key/signature sizes match. rfc-editor.org +2

N1–N4 — Correct

Canonical Ed25519 decoding, scalar bounds, ML-DSA hint restrictions and strict response-norm bounds are appropriate. rfc-editor.org +2

H1 — Correct

FIPS 205 pure-mode signing and verification match Algorithms 22 and 24. nvlpubs.nist.gov +1

K3 — Correct

The 20-byte HKDF info layout is unambiguous, fixed-width and purpose-separated.

I1 — Conditional pass

The hash construction is unambiguous, subject to resolving the vote-message mapping.

D1–D5 — Feasible, not demonstrated

Libcrux supports ML-DSA contexts; aws-lc-rs’s documented empty-context restriction supports the D2 approach. Actual agreement remains unverified. Rust +1

3. Missing tests

* vote_kind_separation: verify independent authorization for every Commonware vote kind.
* reserved_suite_and_role_rejected: reject all inactive registry entries.
* key_purpose_enforced: enforce role restrictions beyond suite membership.
* reference_acceptance_matrix: cover mixed-order and small-order point policies.
* differential_positive_controls: require valid signatures to pass every reference, not merely agreement on invalid inputs.
* kdf_domain_separation: independently verify network, purpose, suite, version and index encoding.
* secret_cleanup_on_error: check controlled secret buffers on failure paths.
* cross_platform_vectors: identical results on Linux, WSL2 and supported native Windows wallet builds.

4. Simplifications

* Keep deterministic signing for every role during S2.
* Keep ZIP-215; do not introduce another production verifier.
* Maintain one context registry rather than duplicating layouts across specifications.
* Use upstream decoding APIs rather than implementing cryptographic arithmetic.
* Keep reserved algorithms unimplemented until needed.

Review limitations

I retrieved the PR, crypto specification, decision 0021, related subsystem specifications and relevant pinned Commonware source. Commonware’s deterministic-signature requirement and vote-domain separation were independently confirmed.

Decisions 0003 and 0009 were not independently retrieved. Dependency feature configurations, vector-source commits, executable tests, audit-tool results and cross-platform behavior remain unverified.

Final disposition: Fix the High finding and tighten the differential-test contract before merging. Retain the existing cryptographic architecture.

## Round 2

Codex re-check of the spec and the code together (PRs #9–#13 and `spike/s2-address`). The same review is saved in `crypto-spec-codex-findings.md` and `crypto-s2-code-codex-findings.md`. Saved verbatim.

# **Kestrel S2 — Independent re-check**

**Scope:** PRs #9–#13 plus `spike/s2-address`, specification and implementation together.

I recovered both original review reports, the project rules, revised specification and decision 0021 directly from GitHub. The three requested comparisons resolve successfully, including the original code baseline `fe4b2849f181238aef3e47079d32b585ffe7a08b`.

All four owner decisions remain closed. No alternative cryptographic architecture or quorum change is proposed.

**Review method:** read-only static inspection. Runtime tests, compiled constant-time behavior and platform-specific results are not independently reproduced.

## **1. Verdict: APPROVE WITH FIXES**

Conditional approval

The original High findings are resolved at the source level. The remaining concerns primarily involve test assurance rather than cryptographic architecture. I would close those before declaring S2 complete.

## **2. Round-1 findings**

Paths are relative to `crates/crypto/src/` unless otherwise specified.

**Specification review — 8 findings**

| Finding                              | Status       | Evidence                                                                       |
| ------------------------------------ | ------------ | ------------------------------------------------------------------------------ |
| High — Vote separation               | Fixed        | C4; `id.rs:55–92`. Independently matches pinned Commonware.                    |
| Medium — N5 torsion analysis         | Fixed        | N5:196–202; covers mixed-order keys, R torsion and cancellation.               |
| Medium — Reference acceptance policy | Fixed        | D5; `differential_tests.rs:328–394`.                                           |
| Medium — Reference versions          | Fixed        | `Cargo.toml:32–40`; `reference_tests.rs:19–71`. Advisory clearance unverified. |
| Medium — Secret-handling guarantees  | Partly fixed | Z1–Z2:244–265; improved guarantees, incomplete test evidence.                  |
| Low — Reserved roles and purposes    | Fixed        | `context.rs:28–35`, `composite.rs:129–134`, `slh.rs:83–89`.                    |
| Low — Phrase bounds and networks     | Fixed        | `kdf.rs:37–43,71–87`.                                                          |
| Low — H2 mutation guarantee          | Fixed        | H2:214–215.                                                                    |

**Implementation review — 8 findings**

| Finding                            | Status | Evidence                                                               |
| ---------------------------------- | ------ | ---------------------------------------------------------------------- |
| High — Ed25519 zeroization         | Fixed  | `composite.rs:61–98,135–139`; upstream drop implementations confirmed. |
| High — Vote domains                | Fixed  | C4; `id.rs:55–92`.                                                     |
| Medium — Honest signature controls | Fixed  | `differential_tests.rs:349–359,417–432`.                               |
| Medium — SLH release vectors       | Fixed  | `nightly.yml:46–64`.                                                   |
| Medium — Unbounded phrase parsing  | Fixed  | `kdf.rs:71–87`.                                                        |
| Low — Permissive N5 expectations   | Fixed  | `reference_tests.rs:108–127,246–265`.                                  |
| Low — Iteration configuration      | Fixed  | `differential_tests.rs:252–272,434–441`.                               |
| Low — Raw-context helpers          | Fixed  | `composite.rs:196–199`, `slh.rs:132–135`.                              |

# **15/16**

findings fixed at source level

15 fixed · 1 partly fixed0 unchanged

## **3. New findings**

| Severity | File / rule                       | Issue and evidence                                                                                                                              | Smallest fix                                                |
| -------- | --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| Medium   | `secret_cleanup.rs:28–49`         | The allocator's safety argument is insufficient for inspecting arbitrary Rust allocation contents, including potentially uninitialized padding. | Use a sound inspection mechanism and validate with Miri.    |
| Low      | `secret_cleanup.rs:55–74,135–165` | No positive detection control. The error-path test demonstrates failed parsing and successful derivation, not failed derivation cleanup.        | Add a detection control and distinguish tested paths in Z1. |
| Low      | `differential_tests.rs:83–102`    | D1 generates deterministic composite signatures. Hedged signing has separate tests but lacks equivalent differential coverage.                  | Include hedged bases in D1.                                 |

### **Critical checks**

- **Ed25519:** Dalek signs; consensus verifies. No production Dalek verification call was found in the inspected paths. Upstream Dalek wipes its seed, expanded scalar and nonce prefix.&#x20;

  [image](https://www.google.com/s2/favicons?domain=https://docs.rs\&sz=32)

  source+1

  &#x20;Byte-equivalence test covers 500 cases. Complete compiled secret-lifetime guarantees remain unverified.

- **C4:** Correct against Commonware `2a4fd93`, specifically `scheme/mod.rs:98–116,142–175`, `utils/src/lib.rs:197–209` and `ed25519/certificate/mod.rs:84`. Actual consensus integration remains future work.

- **D5:** Unanimous rejection of an honest base now fails. Reference disagreements fail; unchanged mutations are excluded appropriately.

- **N5:** Classes and cancellation analysis are correct. Individual reference verdicts are asserted explicitly.

- **A1–A2:** Pass. `address.rs:20–100` implements the specified hash layouts and Bech32m encoding. The final exact re-encoding comparison guarantees canonical acceptance.

- **Hard rules:** No weakening identified in inspected production wrappers. No explicit input-reachable panic found there; transitive dependency behavior remains unverified.

- **Hedging:** Extending hedging to payment requests and handshakes is consistent with the revised design.

## **4. Missing tests**

- Allocator detection control and Miri validation.
- Hedged composite differential coverage.
- OS randomness failure handling.
- Address decoder fuzzing with arbitrary strings.
- Actual Commonware vote integration test when Patch 2 lands.

## **5. Anything to simplify**

| Mechanism                             | Recommendation                                         |
| ------------------------------------- | ------------------------------------------------------ |
| `ed25519-dalek`                       | Keep; justified by zeroization.                        |
| `getrandom`                           | Keep; necessary for hedging.                           |
| `bech32`                              | Keep; preferable to custom encoding.                   |
| Key purposes                          | Keep; clear signing boundaries.                        |
| `Suite::from_id` / `Network::from_id` | Keep; minimal registry validation.                     |
| Scanning allocator                    | Simplify and strengthen its safety argument.           |
| `simd256`                             | Keep; appropriately architecture-scoped and test-only. |

**Evidence limitations:** The attachments were absent, so I used the [repository branch](https://github.com/nate878/kestrel/tree/spike/s2-address?utm_source=chatgpt.com) and pinned Commonware source. Exact candidate head SHA, complete unified patches, CI execution, audit output, full differential results and cross-platform parity remain unverified.

**Merge recommendation:** Address the remaining test-assurance findings and confirm CI. No cryptographic redesign is warranted.
