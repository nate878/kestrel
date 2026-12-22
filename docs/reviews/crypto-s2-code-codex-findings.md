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
