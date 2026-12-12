# 0031: The store prunes its state log on the retention schedule

Date: 2026-12-12
Status: accepted

## Context
S4's measurements found that the store never prunes QMDB's state log (F5). It grows by about 911 bytes per balance update, counted over the state log's own files, and a restart opens all of it. QMDB already prunes to its inactivity floor (CW `qmdb/current/db.rs` `prune`). Its `Proportional` floor policy keeps at most 3n + 1 operations past the floor for n active keys (CW `qmdb/floor.rs`). The store already prunes the archive and history at most once per pruning period, which bounds CW's persisted pins (F3).

## Decision
Owner, 2026-12-12: use QMDB's own pruning, on the existing schedule, with no new mechanism.
- `prune_retained` prunes the state to QMDB's sync boundary whenever it prunes the archive or history for a new period. The boundary is the inactivity floor rounded down to a 256-operation bitmap chunk, and the log is then pruned to the start of the section holding it.
- The state goes first. So a prune stopped part-way is completed by the next call, which prunes the state again.
- A historical sync request whose operations a prune removed is refused, and the syncing node tries another peer (Y1).

## Alternatives considered
- Pruning the state after every block: the log would stay smaller, but QMDB's persisted structures would be pruned far more often than F3's cadence allows, and it is a new schedule.
- A separate pruning marker for the state: a new mechanism, and the state-first order already completes a stopped prune.

## Consequences
- Right after each prune, the log holds at most 3n + 1 operations past the floor for n active keys, including inactive operations `Proportional` leaves above the floor, plus less than one section from the rounding. A restart opens only that.
- Between prunes, the log still grows by one period's operations. At the simulation's sustained 300 payments a second, that is about 36 GB per 2¹⁸-height period. At the community's expected load it is far less. A shorter period, or pruning on a byte threshold, would change this, and would need the owner.
- A node syncing to an older X may lose a peer to the period's prune and retry.
