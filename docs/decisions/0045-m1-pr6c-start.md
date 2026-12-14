# 0045: the node's start: the chain-ID check, RT0's retention and AP6's inputs (M1 PR 6c)

Date: 2026-12-14
Status: accepted (decided by Claude on the owner's standing instructions, 2026-12-14; for the owner's review with 6c)

## Context
6c implements `node::start` (plan Task 5). Three points were not fixed by the plan or the specs:
- **D2's chain-ID check:** the store keeps no chain ID of its own, and the published tip's `Header` has no chain-ID field.
- **R3's retention rule:** the node supplies b (wallet-trust RT0: the last hour in M1 and M2). Nothing said how b is computed.
- **AP6:** "the newer of marshal's newest finalization and the synced entry's". Marshal's newest is in marshal's finalizations archive, which the engine (6d) opens and hands to marshal.

## Decision
- **The chain ID** is read from the committed tip's header in the retained-block archive (`Store::retained(tip)`, decoded as `HeaderM1`). R3 always keeps the tip, and every header carries the chain ID, genesis's included. A tip missing from the archive, or a header that does not decode, is corruption.
- **RT0 by heights:** b = tip − `RT0_HEIGHTS`, with `RT0_HEIGHTS` = 3,600,000 / `SPACING_MS` = 72,000. BV1 spaces blocks at least 50 ms apart, so those heights span at least an hour. b never decreases as the tip grows, as R3 requires. It is far below `SPAN_MAX`, so the R3 alarm (`Retention::capped`: an error log and the `retention_capped` counter) fires only if that ever changes.
  - The retention task calls `StoreTask::prune` every 60 s. The store prunes at most once per period, so most calls write nothing.
- **AP6's inputs:**
  - `start` decodes the synced entry's finalization (`Store::synced_finalization`). One that does not decode is corruption and stops the node.
  - `start::floor(marshal, synced)` picks the newer by round, or `None` for genesis.
  - The engine (6d) reads marshal's newest finalization from the archive it opens, calls `floor` for Simplex's floor, and starts marshal from the synced finalization while the store holds it.

## Alternatives considered
- **Storing the chain ID in the store's metadata:** a storage-format change, for a value every header already carries.
- **RT0 by header timestamps** (the lowest height whose time is within the hour): needs a search of the archive by time at every prune, and keeps less than the heights rule only when blocks are slower than 50 ms, which costs nothing here.
- **Opening marshal's archives in `start`:** their configuration is the engine's (`engine_config_is_pinned`, 6d).

## Consequences
- Rules: none added to the specs. D2, R3 and AP6 are implemented as written.
- The heights rule keeps more than an hour when blocks are slower than 50 ms (about 5 hours at the 250 ms target). The archive stays within R3's bounds either way.
- Revisit RT0's rule when RT1's 7 days arrive (M4): 7 days at 50 ms is 12,096,000 heights, above `SPAN_MAX`, so the cap and its alarm would then decide.
