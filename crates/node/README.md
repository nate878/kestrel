# kestrel-node

Owns the validator and public-node runtime, sync and the setup wizard.

**Spec:** `docs/spec/network.md` (not written yet).

## Public interface

None yet.

## Invariants

- Validator links are always encrypted and authenticated with the hybrid X25519 + ML-KEM-768 handshake, binding chain ID and version.
- Network input never causes unbounded queues, retries or allocations.
- Public nodes never carry votes; they only submit payments and serve blocks, certificates and proofs.
