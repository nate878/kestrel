# kestrel-crypto

Owns the algorithm suite labels, the composite signature format, addresses, key derivation and the differential tests against other implementations.

**Spec:** `docs/spec/crypto.md` (not written yet).

## Public interface

None yet.

## Invariants

- Every signature is the RFC 10073 MLDSA44-Ed25519-SHA512 composite. The context carries chain ID, protocol version and role, and both halves must verify.
- One pinned verifier per scheme. No custom cryptography and no new math.
- Weak and small-order Ed25519 keys are rejected at registration.
- Transaction and vote IDs hash the canonical message, never signature bytes.
- Secrets are zeroized on drop and never logged or formatted.
