# M1 PR 8a: Codex findings and answers

## Round 1 (`m1-pr8a-codex-r1.md`; output `m1-pr8a-codex-r1-output.md`): reject, 1 High, 3 Medium, 1 Low

- **High, state serving hid local errors** (`serve.rs`): confirmed. CW's `serve` propagates journal and proof read errors and `DataCorrupted` (`qmdb/sync/source.rs:558-583`, `qmdb/mod.rs:299-306`). Fixed: `not_held` lists the errors a sound database gives a peer's size or start (range past the database, pruned element or item, a location past CW's bounds, a size that is not a commit boundary, a start below the floor, a pruned historical floor). They get no reply; every other error stops the node. `serve_errors_split_peer_from_local` covers both sides. `no_store_no_reply` sends peer-chosen sizes and starts; it found `NotCommitBoundary` and `BelowInactivityFloor`, which are now listed. Rules: +0. It refines Y6.2's "refused".
- **Medium, cancellation could retire a replacement request** (`fetch.rs`): confirmed (`engine.rs:238-245`, `:547-553`). Fixed with CW's subscriber identities, as Codex proposed. Each request is its own `u64` subscriber, and dropping it retains only that subscriber. A delivery that does not name the waiting request's subscriber has its verdict dropped, so CW retires only the stale subscribers. `Ignored` is no longer used (`routes_hand_each_reply_to_its_request`).
- **Medium, resolver shutdown left waiters pending** (`fetch.rs`): fixed. `request` returns `None` when the mailbox refuses the fetch (`Feedback::Closed`). `sync::start`'s handle is now a watcher that awaits the resolver and then closes the routes, so every waiting `next()` returns `None`.
- **Medium, a blocks reply truncated at a missing held block** (`serve.rs`): confirmed against R3. Fixed:
  - above the tip: no reply;
  - below the archive's floor: the reply ends there;
  - a missing height between the floor and the tip: `Stop::Corrupt`.
  
  Codex suggested a test that injects a missing retained height. None was added: the store has no API that loses one block, and CW's index answers absence from memory (`archive/prunable/storage.rs:470-477`).
- **Low, peak allocation and no compile-time state bound:** answered, not changed.
  - A serve holds its decoded blocks and their encoding: at most 2 × 1 MiB per serve and 8 MiB across `SERVES_MAX`. This is now in the README.
  - The state bound cannot be a `const`: CW's `max_response_size` is not a `const fn`. `largest_sync_reply_fits_the_channel` checks it.
- **Missing test, an offer with a real marshal finalization:** comes in 8c's `m1_state_sync`, where members finalize. Alone in an engine test, a member finalizes nothing.

## Round 2 (`m1-pr8a-codex-r2.md`; output `m1-pr8a-codex-r2-output.md`): reject, 1 High, 2 Medium. Stopped (process rule 3)

- **High, the allowlist hides local corruption** (`serve.rs`, `not_held`): confirmed. CW's `NotCommitBoundary` is a peer's arbitrary historical size, or a corrupt log at the member's own current size; CW returns the same error for both (`qmdb/mod.rs:299-343`). `ItemOutOfRange` can come from CW's internal offsets reader after its own bounds check. This is the second High in a row in state serving's error classification, so patching stops and the design goes to the owner (process rule 3).
  - CW's `ServeError` only wraps the database error (`qmdb/sync/error.rs:11-17`), so CW cannot tell a request naming data the member does not hold from a store failure.
  - `current::Db` exposes no read of one operation, so Kestrel cannot check a size's commit before calling `serve`.
- **Medium, the blocks reply's floor:** valid. `retained_from()` is CW's first indexed height, not the archive's durable floor. Planned fix: expose the durable floor (`BlockArchive::floor`) and check against it. Held until the owner rules.
- **Medium, `accept` leaves the route open:** valid. Planned fix: `accept` closes its own route by subscriber ID. Held until the owner rules.
