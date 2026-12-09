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
