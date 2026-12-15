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

### Owner's ruling (2026-12-15) and the fixes

- **State serving, option B, changed by the owner:** the servable sizes come from what the store holds, and survive a restart. Headers carry no operation count, PR 3's recent-block index holds only digests and timestamps, and CW cannot read the operation at size − 1 without the same ambiguous check (`any/db.rs:510-552`; `ops_historical_proof` defers to it). So, with the owner's choice of a new height journal, the store keeps the **state sizes record**: a CW fixed journal at `-state-sizes`, one u64 per committed height.
  - G2 step 4 appends each block's size after its archive entry, behind a new crash point, `AfterSize`.
  - G4 step 3 checks the tip's size, or appends it if a stop came before.
  - The handover starts the record at X (`init_at_size`).
  - It is pruned with the archive. The storage format version becomes 4.
- **How a request is checked:** `Store::holds_request` requires a size in the record at or above the archive's durable floor (binary search: sizes strictly increase), and a start below the size and at or above the log's oldest operation. Otherwise there is no reply. After the check, every `serve` error stops the node; `not_held` and its error sorting are deleted. The check and the serve run under one read lock, and a prune needs the write lock (`prune_waits_for_a_checked_serve`; `state_requests_held_at_committed_sizes`).
- **Round-2 Mediums fixed:**
  - `Store::backfill_block` uses the archive's durable floor (`missing_retained_block_is_corrupt` at the floor);
  - `Reply::accept` closes its route by subscriber ID (`routes_hand_each_reply_to_its_request`).
- **CW issue draft (not filed):** `docs/research/cw-qmdb-serve-not-held-issue.md`.
- **Rules:** +1 (the state sizes record, G2 step 4); −1 (`not_held`'s error sorting).

## Round 3 (`m1-pr8a-codex-r3.md`; output `m1-pr8a-codex-r3-output.md`): reject, 1 High, 2 Medium. Last round; fixed, not re-reviewed

Codex confirmed that the sizes record closes rounds 1–2's error classification on sound storage.
- **High, a lost oldest sizes blob looked like a prune:** confirmed (`journal/contiguous/fixed.rs:1083-1104`).
  - Fixed: the record's origin (0 at creation, X at a handover) is a second key of the archive's floor record. G4 requires the record to reach down to the higher of the origin and the floor.
  - `restart_halts_on_sizes_record_missing_its_oldest_blob`: losing blob 0 is corruption, and a real prune reopens. With the check removed, the test fails.
  - Tests now use 4 heights per sizes blob.
- **Medium, backfill below the floor after an interrupted prune:** fixed. `backfill_block` checks the durable floor before reading (`backfill_stops_at_the_durable_floor`).
- **Medium, aborting `Sync.handle` left the resolver running:** fixed. The handle's task owns the resolver: dropping it, as an abort does, aborts the resolver and closes the routes (`sync_handle_owns_the_resolver`).
- **Missing tests:**
  - added: a `Boundary` key in `sync_keys_round_trip`;
  - 8b: saturation, replacement and shutdown through the live resolver, and a failed local read stopping the engine;
  - 8c: an offer with a real finalization.
- **Rules:** +0. The origin check refines G4 step 3's sizes check.

## Narrow fix check of round 3 (owner, 2026-12-15; `m1-pr8a-codex-fixcheck.md`; output `m1-pr8a-codex-fixcheck-output.md`)

- **High (sizes record origin) and Medium (backfill floor): closed.** The check also found no wrong G4 decision in either crash window.
- **Medium (handle owns the resolver): partly closed.** An abort before the watcher's first poll skipped building `Owned`, and the resolver kept running.
  - Fixed: `Owned` is built before the spawn and moved into the task, so dropping an unpolled task drops it too.
  - `sync_handle_owns_the_resolver` now also aborts at once. With the old code it fails ("the request still waits").
- **Second narrow check (`m1-pr8a-codex-fixcheck2.md`): verified.** The resolver is aborted and the routes closed whether the abort comes before or after the first poll. CW's runtimes drop an unpolled aborted future (`utils/abort.rs:294`, `utils/handle.rs:255`).
