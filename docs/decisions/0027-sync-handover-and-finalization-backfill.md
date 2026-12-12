# 0027: Handing a synced node over to normal storage, and backfilling finalizations in M1

Date: 2026-12-12
Status: accepted

## Context
A node that syncs from empty storage (storage spec Y1–Y3) ends up with synced state, history and retained blocks. It then has to open like any other node through G4. G4 needs the boundary block X in the write-ahead log with the state changes it would re-apply, but a synced node never executed X and cannot verify X's changes. Y1.4 also recorded the configuration ID as soon as the state was installed, before the other stores existed.

Separately, Y3 asked the storage sync to backfill the finalizations RT3 keeps. Those live in Commonware's marshal, which the node wires up in M1.

## Decision
- **Option A, handover:**
  - the node fills the state (Y1, with no configuration ID), the retained-block archive (Y3, from floor b, resumable from a held run) and the history (Y2, plus X's own leaf);
  - it then writes X's WAL entry, the boundary record for X, and the configuration ID last;
  - the store then opens through G4 (storage spec Y5; Y1.4 amended).
- **Guard:**
  - X's WAL entry has no state changes and is explicitly marked as a synced boundary entry, as a kind byte in the WAL entry;
  - it is never executed or re-applied;
  - at restart, the state must already be at X's root, and a synced entry anywhere else is corruption.
- **Tests:** a crash after every step of the handover must either resume or redo cleanly.
- **Finalizations:** their backfill moves to M1, using marshal's finalization store.

## Alternatives considered
- Change the boundary record or G4's requirements so a synced node needs no WAL entry for X. This lost because it changes the restart rule every node depends on, for a case Option A handles with one marked entry.
- An unmarked WAL entry with empty changes. This lost because G4 could mistake it for a block to re-apply; the owner required an explicit mark.
- Record the configuration ID as soon as the state is installed (Y1.4 as it was). This lost because a directory would then open with its other stores missing.

## Consequences
- A stop anywhere in the handover leaves a directory that refuses to open (Q1), and the handover is redone. Only the state journal and the archive's held run are reused.
- The WAL entry format and the configuration ID change, so data directories made before this change refuse to open. No chain exists yet.
- A node that restarts the handover with a different X backfills the archive again.
- Revisit this when the execution spec replaces the provisional WAL entry (O-S4).
