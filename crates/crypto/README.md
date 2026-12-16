# kestrel-crypto

Owns the algorithm suite labels, the composite signature format, addresses, key derivation and the differential tests against other implementations.

**Spec:** `docs/spec/crypto.md`.

## Public interface

- `context`: `ChainId`, `Suite` (`from_id` rejects the reserved `0x0002` and unassigned values), `CompositeRole` (`tx`, `vote`, `handshake`, `payment-request`), `SlhRole` (`authority-rotate`, `checkpoint`), `CompositeContext` and `SlhContext` (with `trust_update()` and `role()`), `PROTOCOL_VERSION`. Contexts are built only from these roles; reserved roles have no constructor.
- `composite`: `CompositePurpose` (`AccountSpending`: `tx`, `payment-request`; `ValidatorConsensus`: `vote`, `handshake`), `CompositeSigningKey` (`from_bytes(sk, purpose)`, `to_bytes`, `purpose`, `public_key`, `sign`, which rejects a role outside the purpose) and `CompositePublicKey` (`from_bytes`, `as_bytes`, `verify`); `PUBLIC_KEY_LEN` 1,344, `SIGNATURE_LEN` 2,484, `PRIVATE_KEY_LEN` 64.
- `address`: `fingerprint(slh_pk)` and `Address` (`wallet_account(spending_pk, recovery_pk)`; `wallet_account_from_fingerprint(spending_pk, recovery_fingerprint)`, the same A1 address from the fingerprint a genesis account or first-send keys carry; `from_hash`, `hash`, `encode`, `decode`); `ADDRESS_LEN` 61. `decode` accepts only the exact string `encode` gives.
- `id`: `message_id(ctx, msg)`, `SHA-256("KESTREL-ID" ‖ ctx ‖ M)`.
- `slh`: `SlhPurpose` (`AccountRecovery`, `ValidatorAuthority`, `Checkpoint`, `Release`), `SlhSigningKey` (`from_seed(seed, purpose)`, `purpose`, `public_key`, `sign`, which rejects a role outside the purpose) and `SlhPublicKey` (`from_bytes`, `as_bytes`, `verify`) for SLH-DSA-SHA2-128s; `PUBLIC_KEY_LEN` 32, `SIGNATURE_LEN` 7,856, `KEY_SEED_LEN` 48.
- `kdf`: `Phrase` (`parse`, `from_entropy`, `as_str`, `seed`), `MasterSeed` (`to_bytes`, `from_bytes`, to keep it sealed at rest), `passphrase_key(passphrase, salt, iterations)` (K5), `Network` (`Testnet`; `from_id` rejects mainnet `0x00` and unassigned bytes), and one function per purpose: `account_spending_key`, `account_recovery_key`, `validator_authority_key`.
- `Error`: names the failed check; `Error::kind()` is the stable name used in the vectors.
- Test fixture, feature `test-hedged-vote` only: `CompositeSigningKey::sign_hedged_for_test(ctx, msg, rng)`, hedged ML-DSA for any role the key allows, `vote` included (spec M2). Enabled only by `kestrel-sim`; a release build with it fails to compile.

Published vectors are in `vectors/` (spec V1). The differential tests against libcrux (portable and AVX2 ML-DSA backends) and aws-lc-rs are `src/differential_tests.rs` (spec D1–D6); every honest base must pass every verifier, and the nightly workflow runs the full pass bar. `tests/secret_cleanup.rs` checks that every secret key type wipes itself on drop, by requiring `ZeroizeOnDrop` on each type; it inspects no memory (spec Z1). An earlier scan of freed heap memory was removed because it read uninitialized padding.

## Invariants

- Every signature is the RFC 10073 MLDSA44-Ed25519-SHA512 composite. The context carries chain ID, protocol version and role, and both halves must verify.
- One pinned verifier per scheme. No custom cryptography and no new math.
- Verification decodes both halves and both public keys canonically. Small-order Ed25519 keys are rejected on every decode.
- Ed25519 signing is deterministic (RFC 8032) and done by `ed25519-dalek`, which wipes its keys; `ed25519-consensus` is the only Ed25519 verifier. ML-DSA is deterministic for `vote` and `handshake` and hedged for `tx` and `payment-request` (decisions 0021 and 0023).
- Every signing key carries its purpose, checked at signing (spec C3). Votes sign Commonware's per-kind `union_unique` message (spec C4).
- A phrase over 512 bytes is rejected before anything is allocated (spec K1).
- Transaction and vote IDs hash the canonical message, never signature bytes.
- Secrets are zeroized on drop and never logged or formatted.
