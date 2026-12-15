# 0053: state sync over the network (M1 PR 8)

Date: 2026-12-15
Status: accepted (owner, 2026-12-15, on the PR 8 plan, #102): D-1 to D-7 approved; the owner added sync progress for operators (D-1), the serving-time line (D-2), PR 10's measurement of sync speed (D-3) and the release check (D-6)

## Context
Decision 0033 item 8: a member whose store is lost syncs to a finalized header X from its peers, hands over (storage Y5) and rejoins from X's finalization (execution AP6). S4 and M1 PR 2 built everything the syncing node checks and writes, tested with in-process sources. PR 8 adds the network between nodes, the syncing start and the sim. Plan: `docs/superpowers/plans/2026-12-15-m1-pr8-state-sync.md`, which holds the Commonware findings; the lines below are from CW 2026.11.0.

## Decision
- **D-1: sync rides CW's p2p resolver on the sync channel.**
  - The resolver chooses peers by measured throughput, drifting to uniform as retries mount (`commonware-resolver p2p/mod.rs:80-140`). It times out and retries requests (`mod.rs:1-27`). It blocks a peer whose reply the consumer refuses and asks another (`mod.rs:17-21`). A server that drops a request sends an error reply (`mod.rs:23-25`, `engine.rs:371-394`). Marshal runs the same engine on backfill (vendored `marshal/resolver/p2p.rs:73-90`). QMDB's sync `Request` is already a resolver key (`commonware-storage qmdb/sync/source.rs:216`).
  - Keys: `Offer`, `State` (QMDB's request), `Pins(b)`, `Blocks { top, count }`. Values are the server's encoding of the replies `Store` already produces.
  - **Deleted:** Y1.5's retries per peer and the 8-peer limit, and the `Peer` list. A sync no longer fails after 8 peers; it waits until some peer serves, and the operator may stop it and sync to a newer X (decision 0034, residual 1).
  - **Sync progress for operators (owner).** The node has no status endpoint before PR 9; its status is its CW metrics, which CW's runtime serves at `/metrics` once the binary turns it on (`commonware-runtime tokio/telemetry.rs:36-40`; PR 9). The sync adds three: operations fetched, bytes fetched, and the time of the last valid reply (unix milliseconds, as CW's `connected` gauge does); the time since it is the current time less that value. The peer count is CW's own: the consensus network's `connected` and `blocked` peers (`commonware-p2p authenticated/lookup/actors/tracker/metrics.rs:8-27`), and the resolver's pending and active fetches (`commonware-resolver p2p/metrics.rs`). A stalled sync shows a last valid reply that stops advancing.
- **D-2: a server serves at most 4 sync requests at once, across all peers.** A counter in the producer; beyond it, or before the store opens, CW sends its error reply and the requester asks another peer. It replaces network C3's one request per peer and 5 s deadline: CW's producer is not told the requesting peer (`p2p/mod.rs:244-250`), and the requester's `fetch_timeout` replaces the deadline. Serving holds at most 4 replies of 1 MiB.
  - **Numbers (owner):** at 16/s with burst 1, one peer's requests reach the producer at least 62.5 ms apart, so it holds all 4 slots at once only while one serve lasts over 187.5 ms (4 arrivals span 3 gaps). The largest serve reads at most about 330 items from disk (129 operations and one range proof, two paths and the peaks, under 200 digests; CW's frame bound of 122 digests per operation is far above a real proof) or 256 retained blocks, and 1 MiB in all: on the design's minimum SSD (about 0.1 ms a random read, at least 200 MB/s) about 38 ms, a fifth of that. Waiting behind a commit for the store's lock counts too; PR 10 measures real serve times with D-3's sync speed.
- **D-3: `FETCH_BATCH` is the largest n whose CW bound fits one sync frame.** CW's `max_response_size(n, OP_MAX)` (`qmdb/sync/source.rs:355-362`; 122 proof digests, `merkle/proof.rs:1256`; 64 pins, `merkle/mod.rs:42`) plus the resolver's framing at most `SYNC_REPLY_MAX`: about 129 operations, down from 1,024, so about 8 times more requests than real operations need. A compile-time assertion; both sides use it. **PR 10 measures sync speed (owner);** cutting replies by their actual size is the fallback if it is too slow.
- **D-4: no finalizations below X in M1.** X carries its own (Y5 step 4), and nothing in M1 reads one below the tip. Marshal owns finalizations and cannot import one below its floor (vendored `marshal/core/mailbox.rs:694-1067`; `set_floor` prunes below it). Y3's fetch of them moves to M2's public-node history.
- **D-5: who syncs in M1.** A member that lost its store and marshal's data but kept its signer record and vote journal; one that lost its journal retires its key (signer K1 step 5). The caller names the start: `Begin::Genesis` or `Begin::Sync` (the sim; PR 9's `--sync`).
- **D-6: short retention for the sim's pruned-floor cases only.** RT0 12,000 heights, pruning period 512, archive section 256, chosen per scenario when the sim opens a node.
  - **Held under the existing `test-utils` feature,** not a new feature as the plan first proposed: the value exists only under `test-utils`, so a release build has only the production constants, and other sim scenarios keep production retention.
  - **Release check (owner):** CI's `release_has_no_test_utils` covers it unchanged. It resolves `kestrel-node` and `kestrel-cli` each alone, as their release builds do, and fails if `kestrel-execution`'s `test-utils` is on however it was enabled; `kestrel-node`'s own `test-utils` enables it (`crates/node/Cargo.toml`), and the job first proves it detects the feature (`.github/workflows/ci.yml`, `release_has_no_test_utils`). The short values compile only under that feature, so a release build cannot reach them. 8c adds no feature, so the job needs no change.
  - These runs take about 25 minutes and run nightly.
- **D-7: network T6 narrowed.** A malformed frame blocks its sender on the votes, certificates and shards channels; on backfill and sync, CW's resolvers drop a frame that does not decode without blocking (`commonware-resolver p2p/engine.rs:288-300`). A spec correction; no code.
- **The start check (decision 0034's residual):** at every start, a synced entry whose finalization does not name the boundary block is corruption, and the node stops. An offered finalization that names another header is a refused reply: the peer is blocked, never corruption.

Rules: removed Y1.5's retries and peer limit (2), C3's per-peer rule and deadline (2), Y3's finalization fetch (1); added the sync keys (1), the serving bound (1) and the start check (1, already required by 0034). Net −2.

- **D-8 (owner, 2026-12-15, on 8b's Codex round 1, High 2): the offer proves its own size.** Since D-1, the offer and the responses come from different peers, and the witness authenticates the ops root o but not the size e. So a bad offer could get honest responders blocked. The offer reply now carries the last commit's proof: the operation at e − 1, proved against o at exactly e leaves. A failed proof is the offering peer's fault, and every later response at e is checked against an authenticated e. This changes the sync channel's `Tip` wire format; there is no live network. Multi-peer fetching (D-1) stays.
- **D-9 (owner, 2026-12-15, on 8b's Codex round 1, High 3): one no-progress deadline per syncing start.** CW's resolver retries a key without limit (`p2p/fetcher.rs:530-535`). If no valid reply arrives for 10 minutes, the syncing start stops with a clear sync error; the operator restarts, perhaps with a newer X. No per-request counters unless the deadline alone cannot satisfy the hard rule on retries.
  - **Refined (owner, 2026-12-15, on 8b's Codex round 2):** one progress channel, sent where a reply is validated, which restarts a watchdog on CW's monotonic sleep. In the tokio runtime that sleep is `tokio::time::sleep` (`commonware-runtime tokio/runtime.rs:711-713`); only `current()` reads the system clock (`:707-709`). The deadline never reads the clock.
  - **Only real progress resets it:** newly accepted state operations, a newly written block batch, and the offer or pins accepted the first time. A repeated or redundant valid reply does not, so no peer can keep a sync alive forever.
  - The progress metrics count every kind on the same signal.
  - CW's "no response satisfied a request" (`InvalidResponse`) is local: the source runs CW's own check before the engine.
- **D-10 (owner, 2026-12-15, on 8b's Codex round 3; supersedes D-9 and its refinement): one total limit per syncing start.** The progress deadline drew a High in three rounds in a row (process rule 3), so it is replaced by the simpler bound. `SYNC_LIMIT` is 30 minutes, raced against CW's monotonic sleep (`tokio/runtime.rs:711-713`). On expiry the start stops with a clear sync error. The operator restarts it, and the sync resumes from what is already stored (Y1.5, Y5; 8c's `m1_state_sync_restarts`).
  - The progress signal and its reset rules are deleted.
  - The progress metrics stay for operators and drive nothing. Their bytes cover offers, state, blocks and pins.
  - `InvalidResponse` stays local.
- **D-11 (owner, 2026-12-15, on 8c; supersedes D-6): the pruned-floor cases are storage tests.** D-6's retention constants are compile-time in storage and node code. Choosing them per sim scenario needs more than a small test-only change. So the two cases run as storage tests under the store's existing test-only retention: 4-height archive sections, an 8-height pruning period, and `Kept::for_tests(4)`.
  - `handover_at_the_pruned_floor`: X's b is the peer's archive floor, and the offer's s is its pruned sync boundary.
  - `sync_to_a_pruned_x_waits_and_a_newer_x_succeeds`: decision 0034's residual 1.
  - Nothing changes in a release build, and no `test-utils` knob is added.


## Alternatives considered
- Kestrel's own request ids, timeouts, retries and peer choice on the sync channel: CW's resolver written again.
- A per-peer serving limit: CW's producer does not see the peer; the per-peer rate plus the count bound covers it (D-2's numbers).
- Cutting each state reply by its actual size (D-3): needs a re-read loop in the server; kept for PR 10's measurement.
- Fetching finalizations below X (D-4): needs a store outside marshal or a CW change, for data nothing in M1 reads.
- Inferring a sync start from an empty store beside a record with `voted = 1` (D-5): implicit, and wrong for a member that has not voted yet.
- A separate `sim-retention` feature (D-6): one more feature and one more CI check for what `test-utils` already guards.
- Proving the pruned floor only in unit tests (D-6): decision 0033 names it in the sim.

## Consequences
- A syncing start that has not finished in 30 minutes stops with a sync error (D-10). A sync too large to finish in 30 minutes needs restarts, each resuming from what is stored. PR 10 measures sync speed (D-3). Operators see a stall in the metrics before the limit.
- Revisit D-2's bound if PR 10's serve times approach 187.5 ms, and D-3's batch if sync is too slow.
- M2 decides how a public node fetches finalizations below X (D-4).
