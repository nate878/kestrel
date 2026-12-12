# Codex review: S4 PR 4a, state sync (diff mode)

**Mode:** diff. Review `git diff origin/main...HEAD`:
- `crates/execution/src/state/sync.rs`: `State::sync`, the offer checks, the last commit, the replay and the install;
- `crates/execution/src/state/window.rs`: the windowed source in front of one peer;
- their tests and fixtures;
- the storage spec's Y1 correction (commit "Storage spec: Y1 corrections").

**Spec:** `docs/spec/storage.md`: Y1, the Limits table's sync rows, the failure table and Q1. Also wallet-trust T9 (c). CW is pinned at v2026.11.0. The engine is `qmdb/sync/engine.rs`, the Source trait is `qmdb/sync/source.rs` and the current DB's sync is `qmdb/current/sync/mod.rs`.

**Background.**
- S4 PR 4 is split in three: 4a state (this PR), 4b history and backfill (Y2–Y3), and 4c young chains and T13 (Y4).
- The network transport for peers comes with M1. Here a peer is a CW `Source` plus its offer.
- CW's engine verifies operations only against the ops root it is given. Kestrel therefore checks the offer against the header before syncing.
- CW's engine aborts the whole sync on a source error or on a response it refuses (no feedback is given). So one bad response ends the attempt with that peer, and the next peer reuses the operations already verified.
- The spec correction: the window measured its prefix from s, so a resumed sync, which starts past s, was held forever. The prefix is now measured from the engine's lowest operations request.

**Please check:**
1. Each Y1 check is correct and complete. A peer cannot get unverified data installed. The configuration ID is recorded only after the install.
2. The window keeps fetched-but-unapplied operations within the caps, and can never deadlock the engine. That includes a fresh sync, a resumed sync, the boundary request, concurrent first requests polled in any order, and short or over-long batches.
3. Retries, timeouts and the peer limit match the Limits table. Every peer-caused error is a `Reject`, never corruption, and nothing panics on peer input.
4. Resume after an interruption is safe, including after a failed attempt with another peer.
5. The tests check what their names claim. In particular, `sync_fetch_window_bounded`'s greedy peer must actually attack the window.

**Output** (about 500 words at most):
1. Verdict: approve, approve with fixes, or request changes.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix. An empty table is fine.
3. Missing tests: one line each.
