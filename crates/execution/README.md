# kestrel-execution

Owns the ledger, staking, fees and the canonical state root over Commonware QMDB.

**Spec:** `docs/spec/execution.md` (not written yet).

## Public interface

None yet.

## Invariants

- Execution is deterministic: no floating point, no wall-clock time and no hash-map iteration order in state.
- A certified block reaches the write-ahead log before any state is published.
- Corruption stops the node; it is never treated as missing data or as success.
