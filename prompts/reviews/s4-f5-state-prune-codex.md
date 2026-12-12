# Codex review: F5, the store prunes its state log (diff mode)

**Mode:** diff. Review `git diff s4/pass-bar...HEAD` on branch `s4/state-prune`. This PR is stacked on PR 5 (`s4/pass-bar`), whose measurements found F5: the store never prunes QMDB's state log, so the log, and the time to open it, grows with every operation.

**Owner decision (2026-12-12):** fix it with QMDB's own pruning, to its inactivity floor, on the existing once-per-period schedule. No new mechanism.

**Spec:** `docs/spec/storage.md` Q8, R3, Y6.2, the Limits row for the state log, and the test table; `docs/decisions/0031-state-log-pruning.md`. CW is pinned at v2026.11.0; the relevant source is `commonware-storage` `qmdb/current/db.rs` (`prune`, `sync_boundary`) and `qmdb/floor.rs` (`Proportional`).

**What changed:**
- `Store::prune_retained` prunes the state to QMDB's sync boundary first, whenever it prunes the archive or history for a new period (`crates/execution/src/store/mod.rs`).
- Tests:
  - `store::prune_tests::state_log_bounded_across_periods`;
  - a state-only case in `interrupted_prune_reopens`;
  - `store::sync_serve_tests::served_request_refused_after_state_prune`.
- `State::retained` is a test-only accessor.

**Please check:**
1. Is the order right? The state goes first, then the archive, then the history. Does a crash between any two steps reopen and complete on the next call (R3)? Does it never lose a block from s up, nor leave the state behind the published tip?
2. Is pruning safe at the point `prune_retained` runs? Consider:
   - pending (certified, unfinalized) blocks staged on the state;
   - handover and sync serving (Y6);
   - proof jobs that copied their inputs (P1, P4);
   - the WAL's replay after a crash (G4).
   Can any of them need an operation below the sync boundary afterwards?
3. Does the test prove Q8's bound as written? It allows 3n + 1 past the floor, plus QMDB's boundary chunks and one section. Is the bound in the test the one QMDB actually guarantees, or can `sync_boundary` step back further than one chunk?
4. Is anything stated in Q8, decision 0031, the README or STATUS that the code or the tests do not show?

Answer with: a verdict (APPROVE, APPROVE WITH FIXES or REQUEST CHANGES), then findings, each with a severity (High, Medium, Low), the file and line, what is wrong, and a concrete fix. Mark which Mediums change behaviour.
