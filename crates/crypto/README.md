# kestrel-crypto

Owns the algorithm suite labels, the composite signature format, addresses, key derivation and the differential tests against other implementations.

**Spec:** `docs/spec/crypto.md`.

## Public interface

- `context`: `ChainId`, `CompositeRole` (`tx`, `vote`, `handshake`, `payment-request`), `SlhRole` (`authority-rotate`, `checkpoint`), `CompositeContext`, `SlhContext` (with `trust_update()`), `PROTOCOL_VERSION`. Contexts are built only from these roles.
- `composite`: `CompositeSigningKey` (`from_bytes`, `to_bytes`, `public_key`, `sign`) and `CompositePublicKey` (`from_bytes`, `as_bytes`, `verify`); `PUBLIC_KEY_LEN` 1,344, `SIGNATURE_LEN` 2,484, `PRIVATE_KEY_LEN` 64.
- `id`: `message_id(ctx, msg)`, `SHA-256("KESTREL-ID" ‖ ctx ‖ M)`.
- `slh`: `SlhSigningKey` (`from_seed`, `public_key`, `sign`) and `SlhPublicKey` (`from_bytes`, `as_bytes`, `verify`) for SLH-DSA-SHA2-128s; `PUBLIC_KEY_LEN` 32, `SIGNATURE_LEN` 7,856, `KEY_SEED_LEN` 48.
- `kdf`: `Phrase` (`parse`, `from_entropy`, `as_str`, `seed`), `MasterSeed`, `Network::Testnet`, and one function per purpose: `account_spending_key`, `account_recovery_key`, `validator_authority_key`.
- `Error`: names the failed check; `Error::kind()` is the stable name used in the vectors.

Published vectors are in `vectors/` (spec V1). The differential tests against libcrux and aws-lc-rs are `src/differential_tests.rs` (spec D1–D5); the nightly workflow runs the full pass bar.

## Invariants

- Every signature is the RFC 10073 MLDSA44-Ed25519-SHA512 composite. The context carries chain ID, protocol version and role, and both halves must verify.
- One pinned verifier per scheme. No custom cryptography and no new math.
- Verification decodes both halves and both public keys canonically. Small-order Ed25519 keys are rejected on every decode.
- Signing is deterministic in both halves (decisions 0003 and 0021).
- Transaction and vote IDs hash the canonical message, never signature bytes.
- Secrets are zeroized on drop and never logged or formatted.
