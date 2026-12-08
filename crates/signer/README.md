# kestrel-signer

Owns the signing rules on top of Commonware's vote journal, cross-view exclusions, key rotation and coordinated-restart support.

**Spec:** `docs/spec/signer.md` (not written yet).

## Public interface

None yet.

## Invariants

- A vote is durable in the vote journal before it leaves the process; a retry re-sends the stored bytes and never re-signs.
- A restored or copied consensus key is retired, never reused.
- No code path signs without going through the journal.
