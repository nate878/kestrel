# Spec: cryptography

Status: draft (spike S2), revised after Codex round 1
Owner approval: pending

## Purpose

Every Kestrel node and wallet must accept and reject exactly the same signatures, or the chain splits. This spec fixes the byte formats, the acceptance rules, the key derivation and the address format used by `kestrel-crypto`, so that one pinned verifier per scheme decides validity. It adds no new cryptography: everything is a published standard used exactly as written.

## Scope

**Covers:**
- the suite registry, the signature context and key purposes;
- the message a vote signs, for each Commonware vote kind;
- the RFC 10073 MLDSA44-Ed25519-SHA512 composite (signing, verification and encodings);
- canonical decoding of both halves and of public keys;
- message-hash IDs;
- standalone SLH-DSA-SHA2-128s for offline keys;
- BIP-39 → PBKDF2 → HKDF key derivation;
- key fingerprints and addresses;
- handling of secrets;
- the S2 differential tests and the published vectors.

**Does not cover (owned elsewhere):**
- the bytes inside each signed message: the transaction body (protocol spec), the vote subject and Simplex namespace (consensus spec, Patch 2), the handshake transcript (handshake spec, S3), the rotation authorization (signer spec), checkpoints and trust updates (wallet-trust spec);
- the X25519 + ML-KEM-768 handshake (S3): the handshake spec. ML-KEM-768 is Commonware's `MlKem768` (`commonware-cryptography-ml-kem`, backed by aws-lc-sys), and X25519 is Commonware's `X25519` (`x25519-dalek`); no other implementation of either is linked into a node (handshake spec P3, decision 0023);
- phrase generation from OS entropy, and how the owner's keys R, B and C are generated (wallet and release-tooling specs);
- how the chain checks an account's keys against its address (protocol and execution specs).

## Definitions

- **Composite**: RFC 10073 MLDSA44-Ed25519-SHA512, label `COMPSIG-MLDSA44-Ed25519-SHA512` (30 bytes ASCII), OID 1.3.6.1.5.5.7.6.39.
- **Prefix**: RFC 10073 §2.2, the 32 ASCII bytes `CompositeAlgorithmSignatures2025`.
- **ξ**: the 32-byte ML-DSA key-generation seed (FIPS 204, Algorithm 6).
- **B, L**: the Ed25519 base point and group order, L = 2^252 + 27742317777372353535851937790883648493.
- **Canonical point encoding**: the 32-byte compressed encoding of an Edwards point with y < p, and the sign bit clear when x = 0.
- **Small-order point**: a point P with [8]P equal to the identity.
- **Mixed-order point**: P = P₀ + T, where P₀ is a non-identity point of order L and T is a small-order point other than the identity. [L]P ≠ identity.
- **Torsion component**: the T of a mixed-order point.
- **Cofactorless verifier**: an RFC 8032 verifier that checks [S]B = R + [k]A, with k = SHA-512(R ‖ A ‖ M) mod L. ZIP-215 instead checks [8]([S]B − R − [k]A) = identity.

## State and formats

All integers are big-endian. Every decoder takes an exact length and rejects any other length.

### Suite registry

| Suite | Scheme | Public key | Signature | Built |
| --- | --- | --- | --- | --- |
| `0x0001` | Composite MLDSA44-Ed25519-SHA512 | 1,344 | 2,484 | S2 |
| `0x0002` | ML-DSA-44 alone | reserved for retiring Ed25519 (design, Cryptography) | — | — |
| `0x0101` | SLH-DSA-SHA2-128s, FIPS 205 pure mode with context | 32 | 7,856 | S2 |

Decoding a suite value accepts `0x0001` and `0x0101` only (C3).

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

| Role | Suite | Key purpose (C3) | chain_id | ctx length | Signing | Built |
| --- | --- | --- | --- | --- | --- | --- |
| `tx` | `0x0001` | Account spending | The chain | 45 | hedged | M2 |
| `vote` | `0x0001` | Validator consensus | The chain | 47 | deterministic | M1 |
| `handshake` | `0x0001` | Validator consensus | The chain | 52 | deterministic | S3 (identity in force from M1 PR 9b, handshake I1–I4) |
| `payment-request` | `0x0001` | Account spending | The chain | 58 | hedged | M2 |
| `authority-rotate` | `0x0101` | Validator authority | The chain | 59 | deterministic | M3 |
| `checkpoint` | `0x0101` | Checkpoint key C | The chain | 53 | deterministic | M3 |
| `trust-update` | `0x0101` | Release key R or backup key B | 32 zero bytes | 55 | deterministic | M4 |
| `release-genesis` | `0x0101` | R | reserved | — | — | M4 |
| `release-binary` | `0x0101` | R | reserved | — | — | M4 |
| `recovery` | `0x0101` | Account recovery | The chain | 51 | — | reserved |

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
     ‖ network     u8    0x01 testnet; 0x00 mainnet, reserved and inactive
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

### Key fingerprint and address

```
fingerprint = SHA-256("KESTREL-FPR" ‖ suite u16 BE ‖ public key)
addr_hash   = SHA-256("KESTREL-ADDR" ‖ type u8 ‖ suite u16 BE
                      ‖ composite public key (1,344: ML-DSA-44 pk ‖ Ed25519 A)
                      ‖ recovery fingerprint (32))
address     = Bech32m(hrp = "k", data = [type] ‖ 5-bit groups of addr_hash)
```

| Type | 5-bit value | Character | Keys |
| --- | --- | --- | --- |
| Wallet account | 0 | `q` | Composite spending key (suite `0x0001`) and SLH-DSA recovery key (suite `0x0101`) |
| Contract | 1 | `p` | reserved |

An address is 61 characters, all lowercase: `k1`, the type character, 52 characters of hash (256 bits plus 4 zero padding bits) and a 6-character checksum. The wallet-trust spec's checkpoint-key fingerprint is this fingerprint with suite `0x0101`.

## Rules

### Context and keys

C1. A context is built only from the role table above, the protocol version and a 32-byte chain ID, in the layout above. No caller passes free-form context bytes.
- Proved by: unit test `context::layout_matches_spec` (every role's bytes and length).

C2. A key type accepts only the roles of its suite: composite keys only `0x0001` roles, SLH-DSA keys only `0x0101` roles. A signature under one (role, chain_id, protocol_ver) never verifies under any other.
- Proved by: vector `vectors/context-separation.json` (each role's signature fails under every other role, another chain and another version); unit test `context_separation`.

C3. **Reserved entries and key purposes.**
- Decoding a suite value accepts only `0x0001` and `0x0101`. The reserved `0x0002` and every unassigned value are rejected.
- The reserved roles (`release-genesis`, `release-binary`, `recovery`) have no constructor, so no context for them can be signed or verified.
- Every signing key carries the purpose it was made for, fixed when the key is built. Signing rejects a role outside that purpose, per the role table. The account recovery purpose signs nothing until `recovery` is built.
- Proved by: unit tests `reserved_suite_and_role_rejected` and `key_purpose_enforced` (composite and SLH-DSA: every purpose against every role).

C4. **Vote kinds.** A vote's message M is exactly what Commonware's `Signer::sign(namespace, msg)` contract signs (CW `cryptography/src/lib.rs:126-135`): M = `union_unique(kind_namespace, subject)` = varint(len(kind_namespace)) ‖ kind_namespace ‖ subject (CW `utils/src/lib.rs:197-209`).
- kind_namespace is the Simplex namespace followed by `_NOTARIZE`, `_NULLIFY` or `_FINALIZE` (CW `consensus/src/simplex/scheme/mod.rs:142-175`).
- subject is the encoded `Proposal` for notarize and finalize, and the encoded `Round` for nullify (CW `scheme/mod.rs:98-116`).
- Commonware's stock Ed25519 scheme signs the same bytes (CW `cryptography/src/ed25519/certificate/mod.rs:84`).
- The same M is signed, verified and hashed into the vote ID (I1), always under ctx(`vote`, chain_id). So a signature or an ID for one kind never stands for another kind.
- Proved by: unit test `vote_kind_separation` (one subject signed as each kind, framed exactly as Commonware's `union_unique` and written out in the test, so the crate does not depend on Commonware: each signature verifies only as its own kind, and the three IDs differ).

### Composite

M1. **Sign.** `Sign(sk, ctx, M)` follows RFC 10073 §3.2 exactly:
- M' = Prefix ‖ Label ‖ u8(len(ctx)) ‖ ctx ‖ SHA-512(M);
- ML-DSA-44 key pair = `KeyGen_internal(ξ)`; σ1 = ML-DSA-44 `Sign(sk, M', ctx = Label)`:
  - for `vote` and `handshake`, the deterministic variant, rnd = {0}^32 (FIPS 204 §3.4), because Commonware requires deterministic vote signatures (CW `consensus/src/simplex/config.rs:158-160`; decision 0003) and, from the release the handshake spec's P1 names, deterministic signing from every `Signer` (decision 0023);
  - for `tx` and `payment-request`, the FIPS 204 default hedged variant, rnd = 32 fresh bytes from the operating system's generator. If the generator fails, signing returns an error: no signature, no deterministic fallback and no panic (decision 0021);
- σ2 = Ed25519 `Sign(seed, M')` (RFC 8032, deterministic), computed by `ed25519-dalek`. `ed25519-dalek` only signs; `ed25519-consensus` is the only Ed25519 verifier;
- signature = σ1 ‖ σ2.
- Proved by: unit test `composite::m_prime_matches_rfc_sample` (the RFC's M' construction sample, with its label); vector `vectors/rfc10073-mldsa44-ed25519.json` (our public key from the RFC's private key equals the RFC's public key); unit test `dalek_signatures_match_ed25519_consensus` (byte-identical Ed25519 signatures from both crates over random keys and messages); unit test `os_randomness_failure_is_an_error` (a failing generator gives an error for `tx` and `payment-request`).

M2. **Reproducibility.** A `vote` signature is a pure function of key, context and message. A hedged signature is not: two signatures of one message differ, and both verify. Published vectors for every role are made with a test-only deterministic entry point, so they stay reproducible; verification does not depend on how σ1 was made.
- Proved by: vector `vectors/composite-deterministic.json` (each entry is re-signed through the deterministic entry point and compared with the stored bytes); unit tests `consensus_key_signing_is_deterministic` (`vote`, `handshake`) and `hedged_signatures_differ` (`tx`, `payment-request`).
- Test fixture: the cargo feature `test-hedged-vote` adds `CompositeSigningKey::sign_hedged_for_test`, hedged signing under any role the key allows, `vote` included, with a caller-supplied generator. It exists so the simulation can send two valid signatures over one vote subject (consensus spec V10). Only `kestrel-sim`'s dev-dependency enables it, through `kestrel-consensus`'s feature of the same name, and a build without debug assertions (a release build) that enables it fails to compile. It changes no signing path that exists without it.

M3. **Verify.** `Verify(pk, ctx, M, sig)` accepts only if all of these hold, in order:
1. the public key decodes canonically (N1, N3);
2. the signature decodes canonically (N2, N4);
3. ML-DSA-44 `Verify(pk, M', σ1, ctx = Label)` accepts (FIPS 204, Algorithm 3);
4. Ed25519 accepts under ZIP-215 (`ed25519-consensus`) over M'.

Only a Kestrel context reaches `Verify`. The arbitrary-context path that the RFC and ACVP vectors need exists only in test builds and calls the same implementation.
- Proved by: vector `vectors/rfc10073-mldsa44-ed25519.json` (the RFC's signatures with and without context verify); `vectors/composite-deterministic.json`; differential test D1.

### Canonical decoding

N1. **Ed25519 public key A.** A must be a canonical point encoding and must not be a small-order point. Canonicity is checked by decompressing and re-compressing, never by round-tripping a library's byte type. The point is decompressed once for both checks. These checks run whenever a key is decoded, so a key that would fail registration can never verify. A mixed-order A is accepted (N5).
- Proved by: vector `vectors/noncanonical-reject.json` (y ≥ p, the x = 0 sign bit, the eight small-order points, and undecodable y).

N2. **Ed25519 signature.** R must be a canonical point encoding, checked the same way. S must be < L. An R with a torsion component is accepted (N5).
- Proved by: vector `vectors/noncanonical-reject.json` (non-canonical R; S + L; S = L).

N3. **ML-DSA-44 public key.** `pkDecode` followed by `pkEncode` gives back exactly the input.
- Proved by: unit test `mldsa_pk_reencodes`.

N4. **ML-DSA-44 signature.** `sigDecode` (FIPS 204, Algorithm 27) must succeed, including `HintBitUnpack` (Algorithm 21: cut values non-decreasing and ≤ ω, indices strictly increasing within each row, unused index bytes zero) and ‖z‖∞ < γ1 − β. `sigEncode` then gives back exactly the input.
- Proved by: vector `vectors/noncanonical-reject.json` (each hint violation, z at the bound); vector `vectors/acvp-mldsa44-sigver.json` (NIST ACVP pure sigVer with context, through the same decode-and-verify path).

N5. **Classified differences from cofactorless verifiers.** Kestrel keeps ZIP-215 (owner decision, decision 0021). With N1, N2 and N4 in force, its verdicts differ from a cofactorless verifier (here aws-lc-rs and libcrux) only in these three classes. They are decided by the points alone, never by a sample:
- **(a) Small-order A.** Kestrel rejects the key (N1). A cofactorless verifier does not, and accepts forgeries under it. For example, under the identity it accepts R = [s]B with S = s for any message, without a secret key.
- **(b) Mixed-order A = A₀ + T.** For an honest signature, [S]B − R − [k]A = −[k]T. ZIP-215 accepts every honest signature. A cofactorless verifier accepts exactly when [k]T is the identity, which depends on the message. So it rejects some honest signatures. Only whoever made A can make such a key. Kestrel's own key generation never does, since A = [a]B.
- **(c) R with a torsion component.** [S]B − R − [k]A = −T ≠ identity, so ZIP-215 accepts and a cofactorless verifier rejects. Only the holder of A's secret key can produce one: changing R changes k, so a third party cannot add torsion to someone else's signature.

With both (b) and (c), a cofactorless verifier accepts only when the two torsion components cancel. In no class can anyone but the key holder make a signature that Kestrel accepts, and every node runs the same verifier, so none of them is a split. Rejecting torsion in R alone would not remove class (b); removing both would cost a scalar multiplication per key and per signature, and the owner chose not to. The composite still needs its ML-DSA half in every class.
- Proved by: unit test `reference_acceptance_matrix` (vector `vectors/ed25519-torsion.json`: an honest control and each class (a), (b) and (c), plus (b) with [k]T = identity and (b) with (c), each with Kestrel's, libcrux's and aws-lc-rs's exact verdict); test `noncanonical_rejected_by_references` (each reference's exact verdict on every case in `noncanonical-reject.json`).

### Message-hash IDs

I1. A transaction or vote ID is `SHA-256("KESTREL-ID" ‖ ctx(role, chain_id) ‖ M)`, where M is the signed message (for a vote, C4's M). Signature bytes are never an input. The ctx is self-delimiting (a fixed layout with a length-prefixed role), so distinct (role, chain, version, M) give distinct preimages. IDs do not depend on how a signature was made, so hedged signing (M1) leaves them unchanged.
- Proved by: unit tests `id::ignores_signature` (two valid hedged signatures over one message give one ID), `binds_role_and_chain` and `vote_kind_separation`; vector `vectors/ids.json`.

### SLH-DSA

H1. Offline keys use SLH-DSA-SHA2-128s in FIPS 205 pure mode with the Kestrel context (Algorithms 22 and 24). Signing uses the deterministic variant, opt_rand = PK.seed (FIPS 205 §9.2; decision 0021).
- Proved by: vector `vectors/acvp-slhdsa-sha2-128s.json` (NIST ACVP keyGen and pure external sigVer, with context); vector `vectors/context-separation.json` (SLH-DSA roles).

H2. Verification accepts a signature only if the public key is exactly 32 bytes, the signature exactly 7,856 bytes, and FIPS 205 `slh_verify` (Algorithm 24) accepts it under the given context. SLH-DSA has no alternative encodings to normalize. That a modified signature fails is the scheme's security property (FIPS 205 §1), not something Kestrel checks: the tests sample it.
- Proved by: unit test `slh_mutations_rejected` (bit flips at sampled positions in R, the FORS signature and the hypertree signature are all rejected); the ACVP sigVer vectors, including NIST's invalid cases.

### Key derivation

K1. **Phrase.** A phrase is exactly 24 words from the BIP-39 English wordlist (256-bit entropy, 8-bit checksum). Words are separated by runs of ASCII whitespace, and leading or trailing whitespace is ignored. Any other input is rejected: a wrong checksum, another word count, an unknown or upper-case word, or a non-ASCII character. Input longer than 512 bytes is rejected before anything is allocated, and the words are counted before any are collected. The canonical phrase joins the words with single spaces; since it is ASCII, NFKD leaves it unchanged.
- Proved by: unit tests `phrase_rejects_*` (including `phrase_rejects_oversized_input`) and `phrase_normalizes_ascii_whitespace`; vector `vectors/bip39-trezor.json` (the eight 24-word BIP-39 reference vectors).

K2. **Seed.** seed = PBKDF2-HMAC-SHA512(password = canonical phrase, salt = "mnemonic", 2,048 iterations, 64 bytes). Kestrel uses no BIP-39 passphrase. A separate recovery phrase is a second phrase, not a passphrase.
- Proved by: `bip39_reference_vectors` (computed with their passphrase "TREZOR" through the same function); `seed_matches_bip39_crate`.

K3. **Keys.** PRK = HKDF-Extract-SHA256(salt = "KESTREL-KDF", IKM = seed). Each key = HKDF-Expand-SHA256(PRK, info, output length), with info and the output as in the key-derivation table. Network byte `0x01` (testnet) is the only active value: decoding a network byte rejects `0x00` (mainnet, inactive until the mainnet checkpoint) and every other value. Each derived key carries its purpose (C3).
- Proved by: vector `vectors/kdf.json` (restore vectors for an account phrase and an authority phrase: phrase → seed → each purpose's public key, for indices 0 and 1); unit tests `info_layout`, `kdf_domain_separation` (changing any one of kdf version, network, purpose, suite or index alone changes the key, and each field sits at its offset) and `inactive_network_rejected`.

K4. **Hardened only.** Every key needs the seed; there is no public derivation. Watch-only wallets import public keys.
- Proved by: construction (the API derives keys only from a phrase).

K5. **Seeds at rest.** A wallet with a passphrase keeps its seeds (K2) sealed under a key of PBKDF2-HMAC-SHA512(passphrase, salt, iterations), its first 32 bytes; the wallet fixes the count and draws a fresh salt per write. A wallet with none seals them under the empty passphrase with one iteration: no secrecy beyond its owner-only directory (wallet-trust W4).
- Proved by: unit tests `passphrase_key_matches_pbkdf2`, `master_seed_round_trips`.

### Addresses

A1. **Encode.** A wallet account's address is computed from its composite spending public key and its recovery key's fingerprint, exactly as in "Key fingerprint and address". The type character is the 5-bit type value in Bech32's alphabet, followed by the hash converted from 8-bit to 5-bit groups with zero padding (BIP-173), and a Bech32m checksum (BIP-350) over HRP `k` and all the data.
- Proved by: vector `vectors/addresses.json` (keys → fingerprint → address, for the `kdf.json` account phrase at indices 0 and 1).

A2. **Decode.** A string is an address only if it is exactly 61 characters, all lowercase, with HRP `k`, a valid Bech32m checksum (a Bech32 checksum is rejected), type 0 and zero padding bits. Decoding then re-encoding must give back exactly the input. Any other string is rejected, naming the check that failed.
- Proved by: vector `vectors/addresses.json` (rejections: upper and mixed case, another HRP, a Bech32 checksum, one wrong character, the contract and unknown types, a short and a long hash, and non-zero padding); unit test `address_roundtrip`; fuzz target `crypto_address_decode` (arbitrary strings: no panic, and any accepted string re-encodes to itself).

A3. **Strength.** A second key set for a chosen address costs about 2^128 quantum queries (Grover on 256 bits), and about 2^128/√T against T accounts at once: 2^113 at a billion accounts. The address does not name the network: a testnet address is also a well-formed mainnet address. Signatures stay chain-bound (C2), and mainnet's address format is decided at the mainnet crypto checkpoint (decision 0001).
- Proved by: construction.

### Secrets

Z1. **Zeroization guarantee.** These are wiped when dropped, on every path, including errors and unwinding:
- every secret value that Kestrel's own code holds. That is the phrase and its canonical copy, the seed, every derived output, ξ, the Ed25519 seed and the exported composite private key. Each lives in a zeroize-on-drop container from the moment it exists;
- the upstream key types, through their own `ZeroizeOnDrop` with the `zeroize` features enabled: the `ml-dsa` signing key (ξ and the expanded key), the `slh-dsa` signing key, and the `ed25519-dalek` signing key with the expanded key it makes for each signature;
- the `hmac` and `sha2` states (HKDF's PRK, PBKDF2) and `bip39`'s mnemonic, likewise through their `zeroize` features.

`ed25519-consensus` holds no secret: Kestrel uses it only to verify. Secret types implement neither `Clone`, `Display` nor `serde`, and their `Debug` prints `[redacted]`.

**Limits (accepted risk, owner decision 2026-12-09):**
- copies the compiler makes are not wiped: moves of a returned secret (for example `to_bytes`'s result), register spills and temporaries on the stack, and the stack frames of upstream signing and sampling code;
- upstream crates' internal temporaries are wiped only as far as their own `zeroize` features go;
- swap, hibernation and core dumps are outside the crate (wallet and node specs).

No stack scrubbing is done.
- Proved by:
  - **What is tested.** Integration test `tests/secret_cleanup.rs` checks, per type, that each container above implements `ZeroizeOnDrop`. The checks are: `ml-dsa`'s signing and expanded keys, `ed25519-dalek`'s signing key and `Zeroizing<[u8; N]>` (`composite_key_types_wipe_on_drop`); `slh-dsa`'s signing key (`slh_key_type_wipes_on_drop`); and `Zeroizing<String>` and `bip39`'s mnemonic (`kdf_secret_types_wipe_on_drop`). Its positive control, `wipe_check_catches_unwiped_types`, must catch `ed25519-consensus`'s signing key (the round-1 leak) and a plain `[u8; 32]`. The test reads no memory and passes under Miri.
  - **What rests on upstream and on Rust.** No test inspects memory after a drop. Z1 relies on the upstream `ZeroizeOnDrop` implementations wiping fully: `ed25519-dalek`'s per-signature expanded key and the `hmac` and `sha2` states are covered only by their crates' `zeroize` features, not by this test. Error and unwinding paths rely on Rust running every drop on every exit. An earlier heap-scanning test was removed: it read padding bytes that had never been written, which Miri reports as undefined behaviour (Codex round 2).
  - unit tests `debug_is_redacted`;
  - the S2 `zeroize-audit` runs (2026-12-09, x86_64, rustc 1.100.1 and nightly for MIR and IR), first on the original S2 code and again on the round-1 stack (`spike/s2-address`, `40f74b8`). The rerun found no missing source wipes. Every volatile wipe is still present at O2: `ml-dsa`'s signing and expanded keys, the `Zeroizing` seed and output buffers, key derivation and SLH-DSA signing. The other findings are the compiler copies listed under Limits (register spills and stack frames in signing, derivation and `ml-dsa` sampling) or tool false positives: MIR locals credited to the wrong function, and non-volatile `memset`s on non-secret buffers. `ed25519-dalek` keeps its key wipes in its own compiled code, so the audit does not see them; its `ZeroizeOnDrop` is checked by the type test above.

Z2. Kestrel's own code never divides by secret values or indexes by them, and branches on a secret in only one place: phrase parsing (K1), which also looks up words in `bip39`'s wordlist with secret-dependent timing. That happens once, locally, at a restore, and is accepted. Secret-dependent arithmetic otherwise lives only in the pinned upstream crates.
- Proved by: the S2 constant-time check (2026-12-09, x86_64, rustc 1.100.1), run first on the original S2 code and again on the round-1 stack (`spike/s2-address`, `40f74b8`). Kestrel's own functions contain no integer division at opt-level 3, `s` or `z`, and at opt-level 3 nothing compiled into the crate divides. At `s` and `z`, the divisions are in public-data arithmetic only: slice-chunk, SHAKE and SLH-DSA tree-index arithmetic on public lengths, ML-DSA `use_hint` (verification) and Bech32m address encoding. In the rerun, Kestrel's own branches depend only on public values (lengths, roles, key purposes, public keys, signatures and addresses), except in phrase parsing. `ed25519-dalek` signing is compiled in its own crate and is not covered by this check.

### Differential tests (spike S2)

D1. **Composite.** Kestrel's `Verify` is compared with two reference composites built in the test from the RFC 10073 steps: libcrux ML-DSA-44 (ctx = Label) with libcrux Ed25519, and libcrux ML-DSA-44 with aws-lc-rs Ed25519. Inputs are honest signatures under random keys, contexts and messages, half with hedged and half with deterministic ML-DSA, and their mutations (D4). Hedged bases draw rnd from the test's seeded stream, so every input is reproducible.

D2. **ML-DSA-44 alone.** Kestrel's ML-DSA decode-and-verify path is compared with libcrux and aws-lc-rs with an empty context. aws-lc-rs takes no context string, so this is the only place it checks ML-DSA.

D3. **Ed25519 alone.** Kestrel's Ed25519 path (N1, N2, ZIP-215) is compared with libcrux and aws-lc-rs.

D4. **Mutations.** Flips of one to three bits; byte overwrites; truncation and extension; S + L; non-canonical R; hint rewrites (unsorted indices, a decreasing cut, a cut above ω, non-zero padding); z coefficients at ±(γ1 − β); half-splicing between two signatures; another message, context or key.

D5. **Reference contract.**
- **Preprocessing.** Each reference gets the same bytes as Kestrel. The only preprocessing is the composite split (public key at 1,312 bytes, signature at 2,420) and M', which the test computes with its own copy of RFC 10073 §3.2 (`ref_m_prime`). A wrong length is a rejection (RFC 10073 §3.3 step 2). No reference applies Kestrel's canonical or small-order checks.
- **Expected differences.** None in D1–D3: every verdict must equal every reference's verdict. The N5 classes need a chosen point or the secret key, so the D4 mutations do not produce them; they are covered by their own vectors with exact verdicts. Any disagreement fails the run and prints the input. Nothing is filtered or retried.
- **Positive controls.** Every unmutated honest signature must be accepted by Kestrel and by every reference, or the run fails. A harness that let a rejected honest signature pass would fail its own negative control.
- **Count.** `KESTREL_DIFF_ITERS` sets the number of mutated inputs per test. When it is absent the count is 400; any value that is not a positive integer fails the test.
- **Pinned references.** All are patched against every advisory in RustSec as of 2026-12-09, and `cargo deny` checks advisories on every pull request:
  - `libcrux-ml-dsa` 0.0.12 (RUSTSEC-2026-0076, -0077, -0125, -0126);
  - `libcrux-ed25519` 0.0.11 (RUSTSEC-2026-0026, -0075);
  - `aws-lc-rs` 1.19.0 with `aws-lc-sys` 0.47.0 (RUSTSEC-2026-0044 to -0048), in its default non-FIPS build.

  Each run prints the crate versions and the backends in use, and the results table records them. libcrux's ML-DSA picks AVX2 or portable code at run time, so D2 runs the portable and the AVX2 verifiers explicitly, the AVX2 one only where the CPU has AVX2.

D6. **Pass bar.** Zero disagreements across at least 2,000,000 mutated composite signatures (D1) and 1,000,000 each for D2 and D3, in a release build. A mutation that leaves its input unchanged is not counted, and no mutated input may be accepted by every verifier (that would be a second valid encoding). Every non-canonical case in `vectors/noncanonical-reject.json` is rejected.
- Proved by: `src/differential_tests.rs` (`d1_composite`, `d2_mldsa`, `d3_ed25519`), with the count from `KESTREL_DIFF_ITERS`: 400 by default on every pull request, and the full counts in the nightly workflow. The harness itself is tested by `differential_positive_controls` and `iters_rejects_malformed_values`.

### Vectors

V1. Vectors live in `crates/crypto/vectors/` as JSON with hex fields. Each file names its source. External vectors are copied from a pinned commit: RFC 10073 from `lamps-wg/draft-composite-sigs` at `f0627ab`, and NIST ACVP from `usnistgov/ACVP-Server` at `c719d09`. The BIP-39 reference vectors come from `trezor/python-mnemonic` at `b57a5ad`. Kestrel's own vectors are generated once by the ignored `regenerate_vectors` tests and compared with the code on every run. The SLH-DSA signatures are compared only in release builds, where signing is fast. A vector never changes without a spec change.
- Proved by: the tests next to each module that load the vectors.

V2. **Cross-platform.** Every vector test gives the same result on Linux, on Windows and on Linux under WSL2:
- pull-request CI runs the crate's tests, all vector checks included, on Linux and native Windows;
- the nightly workflow runs them again in release builds on both, which adds the SLH-DSA signing vectors.

WSL2 runs the Linux build.
- Proved by: `.github/workflows/ci.yml` (test matrix) and `.github/workflows/nightly.yml` (`crypto-release`).

## Failure handling

- Every decode or verification failure returns an error naming the check that failed (length, which point, S, hint, norm, ML-DSA, Ed25519, suite, network, address field). Callers treat any failure as "invalid" and never as "missing".
- No `unwrap`, `expect` or `panic!` is reachable from input; Clippy denies them. A fuzz target, `crypto_composite_verify`, feeds arbitrary key, signature and context bytes to the decoders and `Verify`.
- Messages are hashed in a streaming fashion. Message size is bounded by the caller's format (protocol spec).
- Signing fails on a role outside the key's purpose, or if hedged signing cannot get randomness.
- Key derivation fails only on an invalid phrase.

## Security argument

- **One verdict everywhere.** One pinned verifier per scheme (RustCrypto `ml-dsa` 0.1.2, `ed25519-consensus` 2.1.0, RustCrypto `slh-dsa` 0.2.0) plus canonical decoding (N1–N4) means every node decides the same way. D1–D3 check this against two independent implementations. N5 names every class where Kestrel differs from them, and its vectors pin each one.
- **No malleable identity.** IDs hash (ctx, M) and never the signature (I1), and two encodings of one subject are never evidence (signer spec D4). Hedged signatures are therefore harmless to IDs.
- **Both halves.** The composite holds while either ML-DSA-44 or Ed25519 holds (RFC 10073 §9). It is EUF-CMA but not SUF-CMA (§9.2.2), which I1 makes harmless.
- **Separation.** The context binds chain ID, version and role into both halves (C1, C2). The label passed to ML-DSA stops a split-off ML-DSA half from verifying as plain ML-DSA (§9.2.3). Commonware's per-kind namespaces keep the three vote kinds apart (C4). Key purposes stop a key from signing another purpose's roles (C3).
- **Hedged where possible.** Wallet signatures (`tx`, `payment-request`) use fresh randomness, which protects them against the fault and side-channel attacks that deterministic ML-DSA invites (FIPS 204 §3.4). The consensus key's signatures (`vote`, `handshake`) stay deterministic because Commonware requires it; that key already signed every vote deterministically, so hedging its handshakes would add little (decision 0023).
- **Addresses.** 256-bit address hashes (A3) commit to both public keys and the recovery key's fingerprint.
- **Assumptions.** The pinned crates implement FIPS 204, FIPS 205, RFC 8032 and ZIP-215 correctly; the deterministic ML-DSA variant is acceptable for votes on home machines (decision 0003, signer spec AR5); the operating system's generator is sound; none of the RustCrypto crates has an independent audit yet (design, Cryptography).

## Test plan

| Rule | Tests and vectors |
| --- | --- |
| C1–C3 | `context::layout_matches_spec`, `context_separation`, `vectors/context-separation.json`, `reserved_suite_and_role_rejected`, `key_purpose_enforced` |
| C4 | `vote_kind_separation` |
| M1–M3 | `composite::m_prime_matches_rfc_sample`, `vectors/rfc10073-mldsa44-ed25519.json`, `vectors/composite-deterministic.json`, `dalek_signatures_match_ed25519_consensus`, `os_randomness_failure_is_an_error`, `consensus_key_signing_is_deterministic`, `hedged_signatures_differ`, D1 |
| N1–N4 | `vectors/noncanonical-reject.json`, `mldsa_pk_reencodes`, `vectors/acvp-mldsa44-sigver.json` |
| N5 | `reference_acceptance_matrix` (`vectors/ed25519-torsion.json`), `noncanonical_rejected_by_references` |
| I1 | `id::ignores_signature`, `binds_role_and_chain`, `vote_kind_separation`, `vectors/ids.json` |
| H1, H2 | `vectors/acvp-slhdsa-sha2-128s.json`, `slh_mutations_rejected`, `slh_signing_is_deterministic`, `vectors/context-separation.json` |
| K1–K3 | `phrase_rejects_*`, `vectors/bip39-trezor.json`, `seed_matches_bip39_crate`, `info_layout`, `kdf_domain_separation`, `inactive_network_rejected`, `spending_key_is_hkdf_output`, `vectors/kdf.json` |
| A1–A3 | `vectors/addresses.json`, `address_roundtrip`, fuzz target `crypto_address_decode` |
| Z1, Z2 | `tests/secret_cleanup.rs` (type checks and positive control), `debug_is_redacted`; `zeroize-audit` and `constant-time-analysis` runs |
| D1–D6 | `src/differential_tests.rs`, `differential_positive_controls`, `iters_rejects_malformed_values`, fuzz target `crypto_composite_verify` |
| V1, V2 | the vector tests; CI on Linux and Windows; nightly `crypto-release` |

## Open questions

None open. Resolved by the owner on 2026-12-09:
1. Transactions use hedged ML-DSA, the FIPS 204 default; votes stay deterministic because Commonware requires it (M1). Claude applied the same reading to `payment-request` and `handshake`, the other roles Commonware does not constrain. Superseded for `handshake` on 2026-12-10 by decision 0023: deterministic.
2. Kestrel keeps ZIP-215 torsion acceptance, with no extra check on R or A (N5).
3. Addresses use a 32-byte hash, `k1` + type character + Bech32m (A1–A3).
4. No stack scrubbing: compiler copies are an accepted risk (Z1).

## Changelog

- 2026-12-09: first draft for spike S2, from the requirements in the signer, consensus and wallet-trust specs and decisions 0003 and 0009.
- 2026-12-09: aligned with the S2 code: test locations, the ACVP and BIP-39 sources, and N5 extended after the references were found to accept forgeries under small-order keys.
- 2026-12-09: revised after Codex round 1 (`prompts/reviews/crypto-spec-codex-findings.md`) and the owner's decisions:
  - vote kinds mapped to Commonware's namespaced messages (C4);
  - reserved suites and roles rejected, and key purposes enforced at signing (C3);
  - hedged signing for every role but `vote` (M1, M2);
  - Ed25519 signing moved to `ed25519-dalek` for zeroization, with `ed25519-consensus` kept as the only verifier (M1, Z1);
  - N5 corrected and extended to classes (a)–(c);
  - the differential contract made exact (D5, D6);
  - zeroization guarantee and its limits (Z1);
  - phrase bounds and inactive networks (K1, K3);
  - H2 restated;
  - addresses specified (A1–A3), with 32-byte hashes;
  - cross-platform vectors (V2).
- 2026-12-10: M2 names the test-only `test-hedged-vote` feature (S1 PR 5a, consensus spec V10; owner-requested after Codex's review of #20).
- 2026-12-10: decision 0023: `handshake` signs deterministically (M1, role table, security argument); ML-KEM-768 and X25519 named as Commonware's (Scope). Code: `CompositeSigningKey::sign` hedges only `tx` and `payment-request`; test `consensus_key_signing_is_deterministic` replaces `vote_signing_is_deterministic`.
- 2026-12-15: K5, seeds at rest under a passphrase key (M1 PR 9c-2; decision 0054 D-5).
