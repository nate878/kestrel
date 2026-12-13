# Upstream issue draft: a chain of unapplied QMDB batches holds a quadratic number of ancestor references

For the owner to file on `commonwarexyz/monorepo`. This is F6's option O3 (decision 0037; `docs/research/f6-memory-under-non-finalization.md`). Kestrel patches it only if upstream declines. No similar issue or PR was found on 2026-12-13 (searches: `ancestor_diffs`, `StaleBatch ancestors`, `batch chain memory ancestors`).

---

**Title:** storage/qmdb: each batch copies its whole ancestor list and bitmap chain, so d unapplied batches hold O(d²) references

**Body:**

Version: v2026.11.0 (`2a4fd93`). On `main` (`c0a2c46`, 2026-12-12), the bitmap's representation has changed, but every term below still holds one entry per ancestor in each batch.

**What happens.** Each batch in a chain of unapplied batches keeps its own list of every reachable unapplied ancestor:
- `qmdb::any` batches keep `ancestor_diffs`, one `Arc` per ancestor's diff (`storage/src/qmdb/any/batch.rs:511`; `:571` on `main`), 1:1 with `bounds.ancestors`. Both are collected when the batch is built (`into_parts`, `batch.rs:2045-2046`).
- Merkle batches keep `ancestors`, one `Arc<BatchData>` per non-empty ancestor (`storage/src/merkle/batch.rs:802`; `:830` on `main`).
- `qmdb::current` gives each child its own copy of its ancestors' bitmap layers. At the pin, `new_batch` calls `trim_committed` (`storage/src/qmdb/current/batch.rs:1210`), which allocates a new `BitmapBatchLayer` wrapper for every uncommitted layer (`:1024-1043`). On `main`, a batch's bitmap is `Overlays`, a `Vec<Arc<ChunkOverlay>>` with one entry per ancestor, which `new_batch` clones (`:978`, `:1179`).

A chain of d unapplied batches therefore holds about d²/2 entries in each of these, even when every batch is empty. The lists can't be shortened: dropping an unapplied ancestor makes a descendant's merkleize fail with `StaleBatch` (`qmdb/chain.rs:19-24`). `trim_committed` (`qmdb/current/batch.rs:1024`) only collapses layers that are already applied.

**Why it matters.** A BFT chain that executes a block when it is notarized, before it is finalized, stages one batch per block on its parent's and applies them only at finalization. So the chain of unapplied batches is as long as finality lags. Suppose notarization continues while finalization stalls: for example, f members withhold finalize votes while one honest member is offline. Then the lag grows without bound, and this term grows with its square, even if every block is empty.

**Measurement.** Kestrel's store stages one `qmdb::current::ordered::variable` batch (SHA-256) and one MMR batch per block. With empty blocks, the heap held by an unapplied chain of depth d is about 65 B × d²:

| Depth | Heap held |
| ---: | ---: |
| 1,024 | 71 MB |
| 2,048 | 276 MB |
| 4,096 | 1.09 GB |

At 4 blocks a second, 16 GB is reached after about an hour of lag.

**Expected.** A batch's memory is its own changes plus O(1) for its link to the ancestors. Memory is then linear in the depth.

**Suggested approach.** Share each ancestor list as a persistent structure, for example a cons list in which every batch holds an `Arc` to its parent's node. Building a batch then costs O(1). Reads walk the shared list in the same root-to-tip order as `ancestor_diffs` and `bounds.ancestors` today. The weak links that detect a dropped ancestor can stay as they are. The bitmap's overlays need the same treatment: a child shares its parent's list instead of copying it.
