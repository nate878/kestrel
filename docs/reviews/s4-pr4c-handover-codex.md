# Codex review: S4 PR 4c, the sync handover (diff mode)

**Mode:** diff. Review `git diff origin/s4/sync-history...HEAD`. This PR is stacked on PR 4b (#41). It changes:
- `crates/execution/src/store/handover.rs`: `Handover` (Y5), with `begin`, `backfill` and `finish`;
- `crates/execution/src/store/{block.rs,disk.rs,recover.rs}`: the WAL entry's kind byte and G4's guard;
- `crates/execution/src/store/archive.rs`: `put_all` and `destroy`;
- `crates/execution/src/state/{sync.rs,config.rs}`: Y1.4 no longer records the ID, and the configuration ID gains the WAL entry's layout;
- tests: `store/handover_tests.rs`, `store/synced_entry_tests.rs`, and one changed test in `state/sync_tests.rs`;
- `docs/spec/storage.md`: Y1.4, Y5, G4 steps 2 and 5, O-S4, the failure table and the test plan;
- `docs/decisions/0027-*.md`.

**Spec:** `docs/spec/storage.md`: Y1–Y5, G2, G4, Q1, O-S4 and the failure table. CW is pinned at v2026.11.0: `archive/prunable`, `journal/segmented/variable` and `qmdb/current/sync`.

**Owner decisions (2026-12-12):**
- **Option A:** fill the state (with no ID), the archive and the history; then write X's WAL entry and the boundary record, and the configuration ID last; then open through G4.
- **Guard:** X's WAL entry has no state changes, is explicitly marked as a synced boundary entry, and is never executed or re-applied.
- **Tests:** a crash after every step of the handover must resume or redo cleanly.

**Please check:**
1. **Crash safety.** At every point a crash can stop `begin`, `backfill` or `finish` (including inside a step, with unsynced writes lost):
   - Does the directory either refuse to open, or open at exactly X?
   - Does the next handover redo it cleanly?
   - Can a leftover archive run, WAL entry, history leaf, boundary record or state journal from an earlier attempt, perhaps for another X or b, survive into the opened store?
2. **The guard.**
   - Can a synced entry ever be executed, re-applied or replayed: in G4 steps 2 and 5, in G5's delivery, or when later blocks commit and the WAL is pruned?
   - Is every other kind, and a synced entry with changes, refused as corruption?
3. **Peer input.**
   - Can a backfill response or pins make the node install anything not hung from X, or report its own storage as corrupt?
   - Is a refused response or refused pins free of side effects?
4. **Bounds.** Is anything unbounded: the digests read from the archive, the WAL scan, or the archive reuse check?
5. **Durability.** We rely on CW's state sync leaving the database durable before the ID is written, and dropped an explicit `sync`. Is that right at `2a4fd93`?
6. **Tests.** Do the tests check what their names claim? Is any path untested?

**Output** (about 400 words at most):
1. Verdict: approve, approve with fixes, or request changes.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix. An empty table is fine.
3. Missing tests: one line each.
