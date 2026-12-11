# kestrel-execution

Owns the ledger, staking, fees and the canonical state root over Commonware QMDB.

**Specs:** `docs/spec/storage.md` (Q1–Q6, state scheme 1; M1–M4 history; R1–R2 receipts); `docs/spec/wallet-trust.md` (S1–S3); `docs/spec/execution.md` (not written yet).

## Public interface

`state` (storage spec Q1–Q6):
- `State::create` records the storage configuration ID in a fresh data directory, then applies the genesis set as one batch. `State::open` refuses a missing or different ID before Commonware opens any database.
- `State::stage(parent, changes)` merkleizes one block's `Changes` (each key once, final value or delete) on its parent's batch, or on the applied state. Values outside 1..=4,096 bytes are refused.
- `State::apply(batch)` applies and durably commits one finalized batch; a stale sibling's batch is refused and changes nothing.
- `State::root`, `scheme1(root)` (the header's `state_root`), `prove_present`, `prove_absent` (both Commonware forms), `prune`.
- `PINNED` and `StorageParams::id`: the root-relevant parameters and the ID derived from them.

`history` (storage spec M1–M4):
- `History::init(context, prefix, strategy, max_leaves)` opens the persisted history MMR; with `max_leaves` it durably discards any longer suffix (G4).
- `History::stage(parent, block_digest)` merkleizes one leaf on a staged parent or on the applied MMR; `batch_root` gives its leaf count and root. `History::apply` applies one staged batch and syncs it.
- `History::root`, `leaves`, `prune(below)` (keeps the root and every retained proof) and `proof(leaves, height)`, built at an anchor's size (M4).
- `hasher()` and `INACTIVE_PEAKS`: `Standard<Sha256>` with `ForwardFold`, `inactive_peaks = 0`.

`receipts` (storage spec R1–R2):
- `leaf(receipt)` is `H("KESTREL-RECEIPT", receipt)`; `root(receipts)` is the header's `receipts_root`; `proof(receipts, index)` rebuilds the tree from the stored receipts. The caller bounds the receipt count.

## Invariants

- Execution is deterministic: no floating point, no wall-clock time and no hash-map iteration order in state.
- Every node holds state in exactly one QMDB instance: `current::ordered::variable`, MMR family, SHA-256, 32-byte chunks, 32-byte keys, values of 1..=4,096 bytes through the codec, default `merkleize`, no commit metadata (Q1). The translator, strategy and buffers are node-local and never change a root.
- A block's changes are one batch; unfinalized blocks are merkleized, never applied (Q2, Q3).
- State proofs prove against the present root only (Q6).
- History leaf i is the block digest of height i; the header at height h carries the root over h leaves. History proofs are built at the anchor's size, never at the current size (M4).
- A certified block reaches the write-ahead log before any state is published.
- Corruption stops the node; it is never treated as missing data or as success.

## Vectors

- `vectors/state-genesis-root.json`: the storage configuration ID, a fixed genesis set, its canonical root and `state_root`.
- `vectors/history-root.json`: history roots over 0, 1, 2, 3, 7 and 64 leaves (M1).
- `vectors/receipts-root.json`: receipt roots over 0, 1, 2, 3 and 1,000 receipts (R1).

Regenerated only with a spec change (`cargo nextest run -p kestrel-execution --run-ignored only regenerate_vectors`).
