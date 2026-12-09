# Codex findings: S2 crypto code (PRs #10–#13)

## Round 1

Reviewed `041301d...fe4b284`. Saved verbatim.

Kestrel S2 — Independent crypto implementation review

1. Verdict

REJECT — corrections required

Review scope	Verified revision
Base — PR #9	041301d89e0cf3476b97e217db12677a70742a0d
Candidate — PR #13	fe4b2849f181238aef3e47079d32b585ffe7a08b
Commonware	2a4fd93
Combined changes	6 commits, 37 files

Combined GitHub comparison⁠￼

The composite verification implementation is generally well structured. I found no demonstrated N1–N4 acceptance bypass in the reviewed production paths.

However, secret zeroization is incomplete, the differential harness has an assurance gap, and the vote-domain issue from the specification review remains unresolved.

These are targeted corrections. No cryptographic redesign is necessary.

2. Findings

Paths below are relative to crates/crypto/src/ unless otherwise stated.

Severity	File:line / rule	Issue	Evidence	Smallest fix
High	composite.rs:38–41, Z1	Incomplete Ed25519 secret zeroization.	The pinned ed25519-consensus 2.1.0 implementation wipes the seed and scalar but leaves sensitive expanded key material unwiped. This is not merely a compiler-generated copy. source	Obtain an upstream zeroization fix and pin it. Preserve the verifier’s acceptance rules.
High — carried forward	context.rs:18–32, C1	Vote-kind separation remains unspecified.	Only one Vote role exists. Commonware requires three separate signing domains. No integration contract specifies their mapping.	Define and test the mapping before integrating Patch 2. This is a specification blocker, not a demonstrated live consensus defect.
Medium	differential_tests.rs:314–356	Honest signatures are not required to verify.	The harness asserts agreement, but unanimous rejection of an unmutated base does not fail the test.	Explicitly require every unmutated base to pass all three verifiers.
Medium	slh_tests.rs:196–202; nightly.yml:43–44	SLH signing-vector drift check is omitted from scheduled release testing.	Ordinary CI runs debug tests; nightly release jobs select only D1–D3.	Add the SLH deterministic-vector test to nightly release CI.
Medium	kdf.rs:59–75	Phrase parsing allocates before enforcing bounds.	collect() consumes the entire supplied phrase before checking its word count.	Enforce a bounded input length and word count before allocation. Update K1 accordingly.
Low	reference_tests.rs:63–70	N5 exception expectations are too permissive.	Small-order cases do not assert exact expected reference verdicts.	Store and enforce expected verdicts individually.
Low	differential_tests.rs:254–258	Invalid iteration configuration silently defaults to 400.	Environment-variable parsing failures are discarded.	Default only when absent; reject malformed values.
Low	composite.rs:127, slh.rs:79	Raw-context verification helpers are available internally in release builds.	These helpers are documented as necessary for external vectors.	Restrict arbitrary-context entry points to tests while sharing the verification implementation.

3. Verified implementation properties

M1–M3: composite construction and both-half verification.

N1–N2: canonical point decoding, small-order key rejection and scalar bounds.

N3–N4: ML-DSA decoding and exact re-encoding.

I1: message-hash IDs contain no signature bytes.

K1–K4: PBKDF2/HKDF construction and fixed-width derivation domains.

D1–D3: differential harness invokes production decoding and verification functions.

Production wrappers: no explicit unwrap, expect or panic! found on reviewed input paths.

I independently confirmed that ml-dsa 0.1.2 performs the strict response-norm check inside Signature::decode. Kestrel does not need to duplicate that arithmetic. source

Commonware’s deterministic-signature requirement is satisfied by the chosen signing construction.

4. Missing tests

* Complete Ed25519 secret-field zeroization regression.
* Commonware vote-kind domain-separation integration test.
* Differential harness negative control that forces unanimous rejection of an honest signature.
* Exact N5 reference-verdict assertions.
* Oversized mnemonic rejection before allocation.
* SLH deterministic-vector drift check in release CI.
* Invalid differential iteration configuration rejection.
* Cross-platform vector parity on Linux, WSL2 and native Windows.

5. Anything to simplify

* Avoid decompressing Ed25519 public keys repeatedly during canonical decoding.
* Keep the existing typed contexts and purpose-specific derivation functions.
* Retain ZIP-215 and deterministic signing.
* Keep all cryptographic arithmetic in upstream libraries.

6. Evidence and limitations

The developer-reported differential results are encouraging:

Test	Inputs	Reported disagreements
D1 Composite	2,041,239	0
D2 ML-DSA	1,029,999	0
D3 Ed25519	1,037,466	0
Total	4,108,704	0

These results were not independently reproduced. Complete upstream zeroization coverage, HKDF intermediate cleanup, compiled constant-time properties, fuzz execution, external vector provenance and Windows compatibility remain unverified.

This was a read-only static review. No repository modifications were made.

Merge gate: HOLD. Correct the secret-zeroization defect, resolve the outstanding vote-domain specification issue, strengthen the differential positive controls and ensure release-vector checks actually run. The existing architecture should remain intact.
