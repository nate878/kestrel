# kestrel-signer

Owns the signing rules on top of Commonware's vote journal, cross-view exclusions and key rotation. Coordinated restart is specified in M4.

**Spec:** `docs/spec/signer.md` (draft, awaiting review).

## Public interface

None yet.

## Invariants

- A vote is durable in the vote journal before it leaves the process; a retry produces identical bytes (deterministic signing).
- A restored or copied consensus key is retired, never reused.
- No code path signs without going through the journal.
