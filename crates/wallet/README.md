# kestrel-wallet

Owns light-client verification, wallet keys and payment requests.

**Spec:** `docs/spec/wallet-trust.md` (not written yet).

## Public interface

None yet.

## Invariants

- The wallet verifies everything itself from a pinned checkpoint; it trusts no server.
- Wallet keys are encrypted at rest, and the recovery words are never written to logs, history or crash reports.
