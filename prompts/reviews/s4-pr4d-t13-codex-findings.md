# Codex findings: S4 PR 4d, T13 and serving a sync

## Round 1 (prompt `s4-pr4d-t13-codex.md`), verbatim

**REQUEST CHANGES**

1. **Medium · changes behaviour — [store/serve.rs:157](crates/execution/src/store/serve.rs:157).** A sync read can stall commits. Commonware holds the read guard through proof construction and journal I/O. Its writer-preferring lock prevents a stream of new readers from starving a queued writer, but an in-flight read has no serving deadline. `max_ops` is also forwarded unchanged, so one request can collect and read the entire remaining range. Cap batches at `FETCH_BATCH` and put a server-side deadline around the shared-source call that drops the future on expiry. Test that a queued commit proceeds after a stalled read is cancelled. Specify both limits in Y6 before exposing this path over the wire.

2. **Medium · test only — [s4_sync_from_empty.rs:209](sim/src/scenarios/s4_sync_from_empty.rs:209).** The first abort happens during state sync, but the counter measures operations served, including the last-commit probe. A restart that discards the entire partial journal can still pass. Stop after an observed recoverable replay prefix, then assert that the retry skips that prefix. The second abort does establish an incomplete backfill after at least two synced responses, and `next() == lowest - 1` checks that the held run was reused.

3. **Medium · test only — [s4_sync_from_empty.rs:247](sim/src/scenarios/s4_sync_from_empty.rs:247).** The fourth peer can pass the test without exercising last-commit validation. Decrementing `e` makes Commonware inspect the operation at the original `e − 2`. If that operation is outside a commit boundary, Commonware refuses to serve it and the test accepts `Reject::Source`. Keep the real `e`, corrupt the last-commit proof, and require the exact `Reject::LastCommit` reason. The first three reasons are checked exactly. Apply the same standard to backfill and pins at lines 277–291. Send a correct first block followed by a wrong digest at the expected height, require `BackfillReject::Chain`, and assert that the cursor did not advance. Require `SyncReject::Root` for the wrong pins of the correct count.

4. **Medium · test and spec only — [storage.md:379](docs/spec/storage.md:379).** T13 shows that seven-operation batches can finish state sync. The one-operation attempt is aborted, and the scenario never checks whether the fetch window holds an out-of-window request. A window bypass could pass T13. State the observed result and cite `sync_fetch_window_bounded` for the buffering claim, or add a skewed workload and assert the window bounds in T13.

5. **Medium · test only — [s4_sync_from_empty.rs:297](sim/src/scenarios/s4_sync_from_empty.rs:297).** The pass bar misses the applied history root. The wallet proof authenticates history at `X.height` leaves, before X’s own leaf. A handover that appends the wrong leaf for X and records the resulting root can still open and pass this proof. Capture the serving member’s applied history root and leaf count under the same guard as X’s offer and compare both after handover. Also assert `retained_from() == Some(b)` and check `next >= b` before constructing each request. The block loop currently compares against member 0 alone. Compare against the members once each has reached X, or name member 0 in the pass bar.

6. **Low — [storage.md:301](docs/spec/storage.md:301).** Y6 should name the exact availability condition. Historical replies use the retained commit at `size − 1`, the requested operations, and the operation-tree proof nodes and boundary pins. The current bitmap and grafted tree are outside this serving path. Qualify availability after pruning, and scope the opening sentence to state operations, history pins, and retained headers and receipts. Finalizations are deferred to M1. In [sync_serve_tests.rs:43](crates/execution/src/store/sync_serve_tests.rs:43), coordinate a commit between two requests for X and add a nonzero-boundary case that checks expiry after pruning. Spawning the committer and joining it afterward leaves the ordering unasserted.

The offer and header are same-commit under the shared guard. Commits take the write guard, and `sync_offer()` reads `self.applied` and the committed state together. T13 uses a seeded deterministic runtime with a 600-second simulated deadline, including the initial height wait and final proof replies. The two progress polls also have 60- and 120-second limits.

`git diff --check` passed. The read-only workspace prevented Cargo from building the test, so I could verify the control flow and pinned Commonware source but could not rerun the seed.

## Round 1: responses

1. **Medium (behaviour), fixed in part; the rest is M1's.** `State`'s `Source` now cuts every operations request to `FETCH_BATCH` (1,024). One read under the lock is therefore bounded whatever a peer asks, and so is the reply's allocation. Red: `served_batches_are_capped`, where a request for every operation was answered with all 35,276. The request queue and a serving deadline belong with the wire frames in M1, as P2–P3 do for proofs, and Y6 now says so.
2. **Medium (tests), answered with a bound.** Measured: the resumed state sync fetched the whole range again (190 operations). This is Y1.5's rule, not a bug. The sim builds production code, with 65,536-operation sections, so the killed sync's journal lies within the undurable tail that CW may lose. T13 now asserts the bound (at most the range once more, plus the last commit), and its spec text says why. Reuse across durable sections is proved by `sync_resumes_after_interruption`, with 4,096-operation test sections. The kill point now waits for 32 served operations.
3. **Medium (tests), fixed.**
   - The fourth peer keeps the real e. Its `Served` answers the last-commit probe with the operation at e − 2 and that operation's proof. T13 requires the exact `LastCommit("the proof does not verify against o")`. The four reasons are compared as one list.
   - The broken backfill sends the right block at `next`, then a block of the right height with one header byte changed. T13 requires `BackfillReject::Chain { height: next - 1 }` and an unmoved `next()`.
   - The wrong pins require `SyncReject::Root`.
4. **Medium (spec), fixed.** T13 step 2 states what is observed: a peer cutting its batches to seven operations completes the sync. It cites `sync_fetch_window_bounded` for the window.
5. **Medium (tests), fixed.**
   - Member 0's history root and leaf count are read under the same guard as X's offer, and the synced store's must equal them.
   - The synced store's `retained_from()` must be b.
   - Every request asserts next ≥ b.
   - Every block b … X is compared with all seven members'.
6. **Low, fixed.**
   - Y6 scopes what a member serves (state operations, pins, retained headers and receipts) and leaves finalizations to M1.
   - Y6 says a request names its size, and that the store does not prune its state yet. `Store` never calls `State::prune`, so there is no expiry to test before that lands.
   - `served_offer_syncs_while_the_member_commits` now commits a block before each request it serves for X, through a wrapping `Source`, and asserts at least two such commits.
