# Spec: cryptography

Status: draft (spike S2)
Owner approval: pending

## Purpose

Every Kestrel node and wallet must accept and reject exactly the same signatures, or the chain splits. This spec fixes the byte formats, the acceptance rules and the key derivation used by `kestrel-crypto`, so that one pinned verifier per scheme decides validity. It adds no new cryptography: everything is a published standard used exactly as written.

## Scope

**Covers:**
- the suite registry and the signature context;
- the RFC 10073 MLDSA44-Ed25519-SHA512 composite (signing, verification and encodings);
- canonical decoding of both halves and of public keys;
- message-hash IDs;
- standalone SLH-DSA-SHA2-128s for offline keys;
- BIP-39 → PBKDF2 → HKDF key derivation;
- handling of secrets;
- the S2 differential tests and the published vectors.

**Does not cover (owned elsewhere):**
- what message each role signs: the transaction body (protocol spec), the vote bytes (consensus spec, Patch 2), the handshake transcript (handshake spec, S3), the rotation authorization (signer spec), checkpoints and trust updates (wallet-trust spec);
- the X25519 + ML-KEM-768 handshake (S3);
- addresses and the recovery-key fingerprint. They are owned by this crate but specified in a later revision, before M2;
- phrase generation from OS entropy, and how the owner's keys R, B and C are generated (wallet and release-tooling specs).

## Definitions

- **Composite**: RFC 10073 MLDSA44-Ed25519-SHA512, label `COMPSIG-MLDSA44-Ed25519-SHA512` (30 bytes ASCII), OID 1.3.6.1.5.5.7.6.39.
- **Prefix**: RFC 10073 §2.2, the 32 ASCII bytes `CompositeAlgorithmSignatures2025`.
- **ξ**: the 32-byte ML-DSA key-generation seed (FIPS 204, Algorithm 6).
- **L**: the Ed25519 group order, 2^252 + 27742317777372353535851937790883648493.
- **Canonical point encoding**: the 32-byte compressed encoding of an Edwards point with y < p, and the sign bit clear when x = 0.
- **Small-order point**: a point P with [8]P equal to the identity.

## State and formats

All integers are big-endian. Every decoder takes an exact length and rejects any other length.

### Suite registry

| Suite | Scheme | Public key | Signature | Built |
| --- | --- | --- | --- | --- |
| `0x0001` | Composite MLDSA44-Ed25519-SHA512 | 1,344 | 2,484 | S2 |
| `0x0002` | ML-DSA-44 alone | reserved for retiring Ed25519 (design, Cryptography) | — | — |
| `0x0101` | SLH-DSA-SHA2-128s, FIPS 205 pure mode with context | 32 | 7,856 | S2 |

Any other suite value is rejected.

### Signature context

The signer spec's layout, now used for every Kestrel signature, composite and SLH-DSA alike:

```
ctx = "KESTREL"            7 bytes ASCII
    ‖ layout       u8      = 0x01
    ‖ protocol_ver u16 BE  = 0x0001 on the testnet
    ‖ role_len     u8
    ‖ role         ASCII, role_len bytes
    ‖ chain_id     [u8; 32]
```

Its length is 43 + role_len.

| Role | Suite | Signer | chain_id | ctx length | Built |
| --- | --- | --- | --- | --- | --- |
| `tx` | `0x0001` | Account spending key | The chain | 45 | M2 |
| `vote` | `0x0001` | Validator consensus key | The chain | 47 | M1 |
| `handshake` | `0x0001` | Validator consensus key | The chain | 52 | S3 |
| `payment-request` | `0x0001` | Account spending key | The chain | 58 | M2 |
| `authority-rotate` | `0x0101` | Validator authority key | The chain | 59 | M3 |
| `checkpoint` | `0x0101` | Checkpoint key C | The chain | 53 | M3 |
| `trust-update` | `0x0101` | Release key R, or backup key B | 32 zero bytes | 55 | M4 |
| `release-genesis` | `0x0101` | R | reserved | — | M4 |
| `release-binary` | `0x0101` | R | reserved | — | M4 |
| `recovery` | `0x0101` | Account recovery key | The chain | 51 | reserved |

### Composite encodings (RFC 10073 §4)

| Item | Bytes | Layout |
| --- | --- | --- |
| Public key | 1,344 | ML-DSA-44 `pkEncode` (1,312) ‖ Ed25519 A (32) |
| Private key | 64 | ξ (32) ‖ Ed25519 seed (32), RFC 10073 SerializePrivateKey |
| Signature | 2,484 | ML-DSA-44 `sigEncode` (2,420) ‖ Ed25519 R (32) ‖ S (32, little-endian) |

### SLH-DSA encodings (FIPS 205)

| Item | Bytes | Layout |
| --- | --- | --- |
| Public key | 32 | PK.seed (16) ‖ PK.root (16) |
| Key seed | 48 | SK.seed (16) ‖ SK.prf (16) ‖ PK.seed (16), the inputs to `slh_keygen_internal` (Algorithm 18) |
| Signature | 7,856 | FIPS 205 signature |

### Key-derivation info

```
info = "KESTREL-KEY"     11 bytes ASCII
     ‖ kdf_version u8    = 0x01
     ‖ network     u8    0x01 testnet; 0x00 reserved for mainnet; others rejected
     ‖ purpose     u8
     ‖ suite       u16 BE
     ‖ index       u32 BE
```

| Purpose | Value | Suite | Output length | Output |
| --- | --- | --- | --- | --- |
| Account spending key | `0x01` | `0x0001` | 64 | Composite private key, ξ ‖ Ed25519 seed |
| Account recovery key | `0x02` | `0x0101` | 48 | SLH-DSA key seed |
| Validator authority key | `0x03` | `0x0101` | 48 | SLH-DSA key seed, from the authority's own phrase |

Any other (purpose, suite) pair is rejected. Validator consensus keys are never derived from a phrase: the signer generates them, and a restored consensus key is retired (signer spec).

## Rules

### Context

C1. A context is built only from the role table above, the protocol version and a 32-byte chain ID, in the layout above. No caller passes free-form context bytes.
- Proved by: unit test `context::layout_matches_spec` (every role's bytes and length).

C2. A key type accepts only the roles of its suite: composite keys only `0x0001` roles, SLH-DSA keys only `0x0101` roles. A signature under one (role, chain_id, protocol_ver) never verifies under any other.
- Proved by: vector `vectors/context-separation.json` (each role's signature fails under every other role, another chain and another version); unit test `context_separation`.

### Composite

M1. **Sign.** `Sign(sk, ctx, M)` follows RFC 10073 §3.2 exactly:
- M' = Prefix ‖ Label ‖ u8(len(ctx)) ‖ ctx ‖ SHA-512(M);
- ML-DSA-44 key pair = `KeyGen_internal(ξ)`; σ1 = ML-DSA-44 `Sign(sk, M', ctx = Label)` with the deterministic variant, rnd = {0}^32 (FIPS 204 §3.4; decisions 0003 and 0021);
- σ2 = Ed25519 `Sign(seed, M')` (RFC 8032, deterministic);
- signature = σ1 ‖ σ2.
- Proved by: unit test `composite::m_prime_matches_rfc_sample` (the RFC's M' construction sample, with its label); vector `vectors/rfc10073-mldsa44-ed25519.json` (our public key from the RFC's private key equals the RFC's public key).

M2. **Deterministic.** The same key, context and message always give identical signature bytes, for every composite role.
- Proved by: vector `vectors/composite-deterministic.json` (each entry is signed twice and compared to the stored bytes).

M3. **Verify.** `Verify(pk, ctx, M, sig)` accepts only if all of these hold, in order:
1. the public key decodes canonically (N1, N3);
2. the signature decodes canonically (N2, N4);
3. ML-DSA-44 `Verify(pk, M', σ1, ctx = Label)` accepts (FIPS 204, Algorithm 3);
4. Ed25519 accepts under ZIP-215 (`ed25519-consensus`) over M'.
- Proved by: vector `vectors/rfc10073-mldsa44-ed25519.json` (the RFC's signatures with and without context verify); `vectors/composite-deterministic.json`; differential test D1.

### Canonical decoding

N1. **Ed25519 public key A.** A must be a canonical point encoding and must not be a small-order point. Canonicity is checked by decompressing and re-compressing, never by round-tripping a library's byte type. These checks run on every decode, so a key that would fail registration can never verify.
- Proved by: vector `vectors/noncanonical-reject.json` (y ≥ p, the x = 0 sign bit, the eight small-order points, and undecodable y).

N2. **Ed25519 signature.** R must be a canonical point encoding, checked the same way. S must be < L.
- Proved by: vector `vectors/noncanonical-reject.json` (non-canonical R; S + L; S = L).

N3. **ML-DSA-44 public key.** `pkDecode` followed by `pkEncode` gives back exactly the input.
- Proved by: unit test `mldsa_pk_reencodes`.

N4. **ML-DSA-44 signature.** `sigDecode` (FIPS 204, Algorithm 27) must succeed, including `HintBitUnpack` (Algorithm 21: cut values non-decreasing and ≤ ω, indices strictly increasing within each row, unused index bytes zero) and ‖z‖∞ < γ1 − β. `sigEncode` then gives back exactly the input.
- Proved by: vector `vectors/noncanonical-reject.json` (each hint violation, z at the bound); vector `vectors/acvp-mldsa44-sigver.json` (NIST ACVP pure sigVer with context, through the same decode-and-verify path).

N5. **ZIP-215 versus cofactorless verifiers.** Kestrel rejects more than aws-lc-rs and libcrux in one class: they do not reject small-order keys, so a forged signature under such a key (for example R = [s]B, S = s under the identity) passes them, while N1 rejects the key. Kestrel accepts more in one class too: with N1 and N2 in force, its Ed25519 acceptance differs from a cofactorless RFC 8032 verifier only when [S]B − R − [k]A is a non-zero small-order point. That needs a torsion component in R or A, and only the holder of A's secret key can produce one, because k hashes R and A. Kestrel accepts these signatures. The composite still needs the ML-DSA half, which also needs the key holder, and every node runs the same verifier, so this is not a split. These inputs are published as vectors and are not mutations in D1–D3 (decision 0021).
- Proved by: vector `vectors/ed25519-torsion.json` (Kestrel accepts; aws-lc-rs and libcrux reject); test `noncanonical_rejected_by_references` (the references reject every encoding case in `noncanonical-reject.json`, and accept a forgery only under a small-order key).

### Message-hash IDs

I1. A transaction or vote ID is `SHA-256("KESTREL-ID" ‖ ctx(role, chain_id) ‖ M)`, where M is the signed message. Signature bytes are never an input. The ctx is self-delimiting (a fixed layout with a length-prefixed role), so distinct (role, chain, version, M) give distinct preimages.
- Proved by: unit tests `id::ignores_signature` (two valid signatures over one message give one ID) and `binds_role_and_chain`; vector `vectors/ids.json`.

### SLH-DSA

H1. Offline keys use SLH-DSA-SHA2-128s in FIPS 205 pure mode with the Kestrel context (Algorithms 22 and 24). Signing uses the deterministic variant, opt_rand = PK.seed (FIPS 205 §9.2; decision 0021).
- Proved by: vector `vectors/acvp-slhdsa-sha2-128s.json` (NIST ACVP keyGen and pure external sigVer, with context); vector `vectors/context-separation.json` (SLH-DSA roles).

H2. Verification accepts only a 32-byte public key and a 7,856-byte signature. SLH-DSA has no alternative encodings: every byte is a hash value, so a mutated signature is simply invalid.
- Proved by: unit test `slh_mutations_rejected` (every bit flip in sampled positions of R, the FORS signature and the hypertree signature is rejected).

### Key derivation

K1. **Phrase.** A phrase is exactly 24 words from the BIP-39 English wordlist (256-bit entropy, 8-bit checksum). Words are separated by runs of ASCII whitespace, and leading or trailing whitespace is ignored. Any other input is rejected: a wrong checksum, another word count, an unknown or upper-case word, or a non-ASCII character. The canonical phrase joins the words with single spaces; since it is ASCII, NFKD leaves it unchanged.
- Proved by: unit tests `phrase_rejects_*` and `phrase_normalizes_ascii_whitespace`; vector `vectors/bip39-trezor.json` (the eight 24-word BIP-39 reference vectors).

K2. **Seed.** seed = PBKDF2-HMAC-SHA512(password = canonical phrase, salt = "mnemonic", 2,048 iterations, 64 bytes). Kestrel uses no BIP-39 passphrase. A separate recovery phrase is a second phrase, not a passphrase.
- Proved by: `bip39_reference_vectors` (computed with their passphrase "TREZOR" through the same function); `seed_matches_bip39_crate`.

K3. **Keys.** PRK = HKDF-Extract-SHA256(salt = "KESTREL-KDF", IKM = seed). Each key = HKDF-Expand-SHA256(PRK, info, output length), with info and the output as in the key-derivation table.
- Proved by: vector `vectors/kdf.json` (restore vectors for an account phrase and an authority phrase: phrase → seed → each purpose's public key, for indices 0 and 1).

K4. **Hardened only.** Every key needs the seed; there is no public derivation. Watch-only wallets import public keys.
- Proved by: construction (the API derives keys only from a phrase).

### Secrets

Z1. Every value holding secret material is zeroized on drop: the phrase, the seed, the PRK, every derived output, ξ, the expanded ML-DSA key, the Ed25519 signing key and the SLH-DSA private key. `ed25519-consensus` zeroizes its key only on request, so Kestrel's wrapper calls it from `Drop`. Secret types implement neither `Clone`, `Display` nor `serde`, and their `Debug` prints `[redacted]`. Exporting the composite private key for the signer record returns a zeroize-on-drop buffer.
- **Residual risk:** copies the compiler makes are not wiped. These are moves of a returned secret (for example `to_bytes`'s 64-byte result built on the stack), register spills in signing and derivation, and the stack frames of upstream ML-DSA sampling. `zeroize` cannot reach them. Scrubbing the stack would be a new mechanism, so it is open question 4.
- Proved by: unit tests `debug_is_redacted`; the S2 `zeroize-audit` run (2026-12-09: no missing source wipes, the volatile wipes survive at O2, and the residual copies above).

Z2. Kestrel's own code never divides by secret values or indexes by them, and branches on a secret in only one place: phrase parsing (K1), which also looks up words in `bip39`'s wordlist with secret-dependent timing. That happens once, locally, at a restore, and is accepted. Secret-dependent arithmetic otherwise lives only in the pinned upstream crates.
- Proved by: the S2 constant-time check (2026-12-09, x86_64, rustc 1.100.1): Kestrel's own functions contain no integer division at opt-level 3, `s` or `z`; at opt-level 3 nothing compiled in the crate divides. At `s` and `z` the divisions are in slice-chunk, SHAKE and SLH-DSA tree-index arithmetic on public lengths, and in ML-DSA `use_hint` (verification, public data).

### Differential tests (spike S2)

D1. **Composite.** Kestrel's `Verify` is compared with two reference composites built in the test from the RFC 10073 steps: libcrux ML-DSA-44 (ctx = Label) with libcrux Ed25519, and libcrux ML-DSA-44 with aws-lc-rs Ed25519. Inputs are honest signatures under random keys, contexts and messages, and their mutations (D4).

D2. **ML-DSA-44 alone.** Kestrel's ML-DSA decode-and-verify path is compared with libcrux and aws-lc-rs with an empty context. aws-lc-rs takes no context string, so this is the only place it checks ML-DSA.

D3. **Ed25519 alone.** Kestrel's Ed25519 path (N1, N2, ZIP-215) is compared with libcrux and aws-lc-rs.

D4. **Mutations.** Flips of one to three bits; byte overwrites; truncation and extension; S + L; non-canonical R; hint rewrites (unsorted indices, a decreasing cut, a cut above ω, non-zero padding); z coefficients at ±(γ1 − β); half-splicing between two signatures; another message, context or key.

D5. **Pass bar.** Zero disagreements, meaning every verdict equals every reference's verdict, across at least 2,000,000 mutated composite signatures (D1) and 1,000,000 each for D2 and D3, in a release build. A mutation that leaves its input unchanged is not counted, and no mutated input may be accepted by every verifier (that would be a second valid encoding). Every non-canonical case in `vectors/noncanonical-reject.json` is rejected.
- Proved by: `src/differential_tests.rs` (`d1_composite`, `d2_mldsa`, `d3_ed25519`), with the count from `KESTREL_DIFF_ITERS`: 400 by default on every pull request, and the full counts in the nightly workflow.

### Vectors

V1. Vectors live in `crates/crypto/vectors/` as JSON with hex fields. Each file names its source. External vectors are copied from a pinned commit: RFC 10073 from `lamps-wg/draft-composite-sigs` at `f0627ab`, and NIST ACVP from `usnistgov/ACVP-Server` at `c719d09`. The BIP-39 reference vectors come from `trezor/python-mnemonic` at `b57a5ad`. Kestrel's own vectors are generated once by the ignored `regenerate_vectors` tests and compared with the code on every run (the SLH-DSA signatures only in release builds, where signing is fast). A vector never changes without a spec change.
- Proved by: the tests next to each module that load the vectors.

## Failure handling

- Every decode or verification failure returns an error naming the check that failed (length, which point, S, hint, norm, ML-DSA, Ed25519). Callers treat any failure as "invalid" and never as "missing".
- No `unwrap`, `expect` or `panic!` is reachable from input; Clippy denies them. A fuzz target, `crypto_composite_verify`, feeds arbitrary key, signature and context bytes to the decoders and `Verify`.
- Messages are hashed in a streaming fashion. Message size is bounded by the caller's format (protocol spec).
- Key derivation fails only on an invalid phrase or a rejected (network, purpose, suite) value.

## Security argument

- **One verdict everywhere.** One pinned verifier per scheme (RustCrypto `ml-dsa` 0.1.2, `ed25519-consensus` 2.1.0, RustCrypto `slh-dsa` 0.2.0) plus canonical decoding (N1–N4) means every node decides the same way. D1–D3 check this against two independent implementations, and N5 names the single classified difference.
- **No malleable identity.** IDs hash (ctx, M) and never the signature (I1), and two encodings of one subject are never evidence (signer spec D4).
- **Both halves.** The composite holds while either ML-DSA-44 or Ed25519 holds (RFC 10073 §9). It is EUF-CMA but not SUF-CMA (§9.2.2), which I1 makes harmless.
- **Separation.** The context binds chain ID, version and role into both halves (C1, C2), and the label passed to ML-DSA stops a split-off ML-DSA half from verifying as plain ML-DSA (§9.2.3).
- **Assumptions.** The pinned crates implement FIPS 204, FIPS 205, RFC 8032 and ZIP-215 correctly; the deterministic ML-DSA variant is acceptable on home machines (decision 0003, signer spec AR5); none of the RustCrypto crates has an independent audit yet (design, Cryptography).

## Test plan

| Rule | Tests and vectors |
| --- | --- |
| C1, C2 | `context::layout_matches_spec`, `context_separation`, `vectors/context-separation.json` |
| M1–M3 | `composite::m_prime_matches_rfc_sample`, `vectors/rfc10073-mldsa44-ed25519.json`, `vectors/composite-deterministic.json`, D1 |
| N1–N4 | `vectors/noncanonical-reject.json`, `mldsa_pk_reencodes`, `vectors/acvp-mldsa44-sigver.json` |
| N5 | `vectors/ed25519-torsion.json`, `noncanonical_rejected_by_references` |
| I1 | `id::ignores_signature`, `binds_role_and_chain`, `vectors/ids.json` |
| H1, H2 | `vectors/acvp-slhdsa-sha2-128s.json`, `slh_mutations_rejected`, `slh_signing_is_deterministic`, `vectors/context-separation.json` |
| K1–K3 | `phrase_rejects_*`, `vectors/bip39-trezor.json`, `seed_matches_bip39_crate`, `info_layout`, `spending_key_is_hkdf_output`, `vectors/kdf.json` |
| Z1, Z2 | `debug_is_redacted`; `zeroize-audit` and `constant-time-analysis` runs |
| D1–D5 | `src/differential_tests.rs`, fuzz target `crypto_composite_verify` |

## Open questions

1. Should transactions and payment requests use hedged ML-DSA instead of the deterministic variant? S2 makes every composite role deterministic (decision 0021). Owner decides.
2. Should Kestrel also reject a torsion component in R, at about one extra scalar multiplication per verification, so that it matches cofactorless verifiers exactly (N5)? Owner decides.
3. Addresses and the recovery-key fingerprint: specify before M2. Claude drafts, owner approves.
4. Should signing and derivation scrub the stack afterwards, to remove the compiler's copies (Z1)? It is a new mechanism. Owner decides; a hardware or OS key store in the wallet is the alternative.

## Changelog

- 2026-12-09: first draft for spike S2, from the requirements in the signer, consensus and wallet-trust specs and decisions 0003 and 0009.
- 2026-12-09: aligned with the S2 code: test locations, the ACVP and BIP-39 sources, and N5 extended after the references were found to accept forgeries under small-order keys.
