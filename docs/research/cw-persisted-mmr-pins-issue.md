# Upstream issue draft: persisted Merkle structure keeps obsolete pins after pruning

For the owner to file on `commonwarexyz/monorepo`. Found by Codex while reviewing S4 PR 3c (#34). Kestrel's mitigation: retention pruning runs at most once per 1,024-block archive section (storage spec R3, M3). Test: `repeated_pruning_bounds_history_pins`.

---

**Title:** storage/merkle: persisted `Merkle::prune` never removes obsolete pinned-node entries from metadata

**Body:**

Version: v2026.11.0 (`2a4fd93`). The code is unchanged on `main` as of 2026-12-11.

**What happens.** Each `prune(loc)` on a persisted Merkle structure (`storage/src/merkle/persisted/full.rs`) calls `update_metadata`. That function writes one `NODE_PREFIX` entry for every position in `F::nodes_to_pin(loc)`, then writes the new pruning boundary. It never removes entries for positions that an earlier boundary pinned and the new one does not. `init` reads the pins it needs and leaves the others in place. Only `init_sync` trims them, with `retain` to the current boundary's pins.

So when an application prunes repeatedly as its retention window moves, the metadata partition grows by up to one entry per prune, without limit. For a chain that produces a block every 250 ms and prunes once per 1,024 blocks, that is about 123,000 entries a year. Each new key also makes `Metadata::sync` rewrite the whole blob, not just patch it (`metadata/storage.rs`), so every later prune writes more data.

**Measurement.** We built an MMR with 256 leaves (SHA-256, `items_per_blob` = 64), then called `prune(Location::new(n))` for n = 1, 2, …, 256 and closed the structure. Reopening the metadata partition then showed:

| Prunes | `NODE_PREFIX` entries | Entries `nodes_to_pin(256)` needs |
| ---: | ---: | ---: |
| 256 (every leaf) | 256 | 1 |
| 64 (every 4 leaves) | 64 | 1 |
| 1 (straight to 256) | 1 | 1 |

Each table also held one `PRUNED_TO_PREFIX` entry.

**Expected.** After `prune(loc)` is durable, metadata holds only the pins in `nodes_to_pin(loc)` plus the boundary, as `init_sync` already ensures.

**Suggested fix.** In `update_metadata`, before `put_sync`, drop the `NODE_PREFIX` keys not in `nodes_to_pin(prune_loc)`, using the same `retain` call as `init_sync`. This is crash-safe: the new pins and the new boundary are committed by the same atomic metadata sync, and journal pruning happens only after that sync. If the process stops before the sync, the old boundary and its pins are still intact.

A cheaper interim alternative: run the same `retain` in `init`, so that a restart at least trims the stale entries.
