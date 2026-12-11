# kestrel-execution

Owns the ledger, staking, fees and the canonical state root over Commonware QMDB.

**Specs:** `docs/spec/storage.md` (Q1–Q6, state scheme 1); `docs/spec/wallet-trust.md` (S1–S3); `docs/spec/execution.md` (not written yet).

## Public interface

`state` (storage spec Q1–Q6):
- `State::create` records the storage configuration ID in a fresh data directory, then applies the genesis set as one batch. `State::open` refuses a missing or different ID before Commonware opens any database.
- `State::stage(parent, changes)` merkleizes one block's `Changes` (each key once, final value or delete) on its parent's batch, or on the applied state. Values outside 1..=4,096 bytes are refused.
- `State::apply(batch)` applies and durably commits one finalized batch; a stale sibling's batch is refused and changes nothing.
- `State::root`, `scheme1(root)` (the header's `state_root`), `prove_present`, `prove_absent` (both Commonware forms), `prune`.
- `PINNED` and `StorageParams::id`: the root-relevant parameters and the ID derived from them.

## Invariants

- Execution is deterministic: no floating point, no wall-clock time and no hash-map iteration order in state.
- Every node holds state in exactly one QMDB instance: `current::ordered::variable`, MMR family, SHA-256, 32-byte chunks, 32-byte keys, values of 1..=4,096 bytes through the codec, default `merkleize`, no commit metadata (Q1). The translator, strategy and buffers are node-local and never change a root.
- A block's changes are one batch; unfinalized blocks are merkleized, never applied (Q2, Q3).
- State proofs prove against the present root only (Q6).
- A certified block reaches the write-ahead log before any state is published.
- Corruption stops the node; it is never treated as missing data or as success.

## Vectors

`vectors/state-genesis-root.json`: the storage configuration ID, a fixed genesis set, its canonical root and `state_root`. Regenerated only with a spec change (`cargo nextest run -p kestrel-execution --run-ignored only regenerate_vectors`).
