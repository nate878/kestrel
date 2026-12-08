# kestrel-protocol

Owns the transaction, block header, certificate and handoff formats, and their canonical encodings.

**Spec:** `docs/spec/formats.md` (not written yet).

## Public interface

None yet.

## Invariants

- Each value has exactly one encoding; every non-canonical encoding is rejected.
- Decoding network input never allocates without a bound.
- Every wire format has a fuzz target in `fuzz/` and published test vectors.
