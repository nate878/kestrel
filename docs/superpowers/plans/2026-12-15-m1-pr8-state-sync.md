# M1 PR 8: state sync, Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a member whose store is lost syncs to a finalized header X from its peers over the sync channel, hands over (storage Y5) and rejoins: marshal and Simplex start from X's finalization (execution AP6). Members serve sync from their committed stores (Y6) within a fixed bound. Decision 0033 item 8.

**Status:** approved (owner, 2026-12-15), recorded in decision 0053 with the owner's additions: sync progress in the node's metrics (D-1), the serving-time numbers (D-2), PR 10 measures sync speed (D-3), and the release check (D-6).

**What exists (S4, PR 2):** everything the syncing node checks and writes is in `kestrel-execution`, tested with in-process sources:
- Y1's verified state sync (`State::sync`, `Window`), its offer checks and limits (`state/sync.rs`, `state/window.rs`);
- Y2's history from pins (`History::sync_from`, `History::pins`);
- Y3's backfill checks and Y5's crash-safe `Handover` (`store/handover.rs`);
- Y6's serving reads: `Store::sync_offer`, the store as a CW sync `Source`, `Store::retained`;
- AP6's start from the synced entry's finalization (`node::start::floor`).

PR 8 adds only the network between them, the syncing node's start, and the sim.

**Architecture:**
- **One CW p2p resolver on the sync channel (D-1).** It is `commonware_resolver::p2p::Engine`, the same engine marshal runs on the backfill channel. It is started before the store exists and runs for the life of the process.
  - **Keys** (`node::sync::Key`, D-1's wire format):
    - `Offer`: the server's published tip;
    - `State(qmdb::sync::Request)`: CW's own request, which is already a resolver key;
    - `Pins(b)`;
    - `Blocks { top, count }`.
  - **Values:** the server's encoded reply, as CW's `Bytes`.
- **Serving (`node::sync::Producer`).** It answers from the published store and marshal:
  - `Offer`: `sync_offer` plus `get_finalization` at the tip; with no finalization, no reply (Y6's `busy`).
  - `State`: the store's `Source`, cut to `FETCH_BATCH`.
  - `Pins`: `History::pins`.
  - `Blocks`: `Store::retained`, newest first, cut to fit the frame.
  - **Bound:** at most 4 serves at once, across all peers (D-2). Beyond that, or while the node has no store, the request gets no reply, and CW sends its error reply.
- **Requesting (`node::sync::Fetch`).** The resolver's `Consumer` hands each delivery to the task that asked for the key. That task's verdict becomes CW's `Outcome`: valid resolves the key; refused blocks the peer and retries elsewhere.
  - QMDB's `Feedback::reject` maps to `Invalid`.
  - Through this adapter the node gets:
    - a CW sync `Source` for `Handover::sync_state` (one source, wrapped in `Window` as today);
    - the offer;
    - the pins;
    - backfill responses.
- **The syncing start (D-5).** `start::start` takes `Begin::Sync`. It fetches an offer, verifies the header's finalization (`finalized_block` names it, signed by the committee), and takes that header as X. Then it runs `Handover` (`begin`, `sync_state`, `backfill` until `next()` is `None`, `finish` with the pins and X's finalization) and continues as a normal start through G4. AP6 is unchanged.
- **The 0034 residual that halts:** at every start, a synced entry whose finalization does not name the boundary block is corruption, and the node stops (`Stop::Corrupt`). Today `decode_synced` only decodes it (`start.rs:331-341`).

**Tech Stack:** Rust 2024; Commonware 2026.11.0:
- `commonware_resolver::p2p` (`Engine`, `Config`, `Producer`, `Consumer`, `Outcome`);
- `commonware_storage::qmdb::sync` (`Request`, `Response`, `Source`, `Feedback`, `max_response_size`);
- marshal's `Mailbox::get_finalization` and `Start::Floor`;
- the deterministic runtime and the simulated network.

Kestrel crates: `kestrel-node` and `kestrel-sim`; `kestrel-execution` for D-3's constant and the limits only.

**Spec:**
- `docs/spec/storage.md` Y1, Y3, Y6 and the Limits;
- `docs/spec/network.md` C1's table, C3, T6;
- `docs/spec/execution.md` AP6;
- decision 0033 item 8 and decision 0034's residuals.

## Commonware first (process rule 1)

Pinned v2026.11.0; resolver and storage under `~/.cargo/registry/src/*/commonware-*-2026.11.0`; marshal vendored.

**What CW provides, used as is:**
- **The p2p resolver** does sync's requester work: peer choice, timeouts, retries and blocking.
  - Request ids, timeouts and retries: `resolver/src/p2p/mod.rs:1-27`; `config.rs` `fetch_timeout`, `fetch_retry_delay`.
  - Peer choice weighted by each peer's measured useful bytes per second, drifting to uniform as retries mount: `mod.rs:80-117`, `119-140`.
  - A peer whose reply the consumer judges `Invalid` is blocked through the network's `Blocker`, and the key is retried elsewhere: `mod.rs:17-21`.
  - A server whose producer drops the request sends an error reply, and the requester retries: `mod.rs:23-25`; `engine.rs:371-394`.
  - Marshal already runs one of these on the backfill channel: `marshal/resolver/p2p.rs:73-90`.
- **QMDB sync is built to ride on it:**
  - `qmdb::sync::Request` implements the resolver's `Span` key trait: `storage/src/qmdb/sync/source.rs:216`.
  - `Response` has a codec: `312-389`.
  - `Feedback` reports a response's validity back to the source: `420-450`.
  - Serving is `Source::serve`: `459-479`. Kestrel's store already implements it, capped to `FETCH_BATCH` (`state/sync.rs:140-160`).
  - The target is trusted input that sync neither chooses nor authenticates (`qmdb/sync/mod.rs:1-12`). So Y1.1–1.2's offer checks stay Kestrel's.
- **Marshal** gives the tip's finalization (`core/mailbox.rs:726`) and starts from a floor finalization (`config.rs:26`; AP6, decision 0047). After the handover it backfills every block above X itself (G5). PR 8 adds nothing for blocks above X.

**What CW does not provide:**
- **No CW adapter between QMDB's `Source` and the resolver.** `resolver/src/delivery.rs` and `opaque.rs` handle delivery lifecycles, and no CW crate uses the resolver for QMDB. Kestrel's `Fetch` adapter is the one new piece of glue, a few dozen lines.
- **No peer identity in the producer.** `Producer::produce(key)` gets only the key (`p2p/mod.rs:244-250`), and the engine serves every request concurrently in an unbounded pool (`engine.rs:73-77`, `397-410`). So C3's "one request per peer at a time" cannot be enforced from Kestrel's side (D-2).
- **Undecodable frames are not blocked.** The resolver drops a frame that does not decode, without blocking its sender (`engine.rs:288-300`). Marshal's backfill does the same, as PR 7b found. Network T6's "a malformed frame on a consensus channel is blocked" holds for votes, certificates and shards only (D-7).
- **Marshal cannot import a finalization below its floor.** Its public calls are reads, hints and `set_floor` (`core/mailbox.rs:694-1067`), and `set_floor` prunes below the floor (decision 0034, `actor.rs:2740-2752`). So Y3's fetch of the last hour's finalizations below X has nowhere to go (D-4).

## Owner decisions needed

- **D-1: sync rides CW's p2p resolver on the sync channel.**
  - **Deletes from Y1.5:** the per-peer retry count and the peer limit (`RETRIES_PER_PEER`, `PEERS_MAX`). Also the `Peer { offer, source }` list: one network source replaces it. The tests `peer_dropped_after_its_retries` and `sync_fails_after_peer_limit` go; `faulty_peers_dropped_and_next_tried` becomes "a refused reply blocks its peer and the key is served by another".
  - **Replaces:** C3's 5 s serving deadline, with the requester's `fetch_timeout` (10 s, the Limits' per-request timeout).
  - **Adds:** the four-key wire format above. Each value is the server's encoding of the reply that `Store` already produces.
  - **Behaviour change:** a sync never "fails after 8 peers". It waits, retrying at CW's pace, until some peer serves. Progress is logged, and the operator can stop it and sync to a newer X (decision 0034, residual 1).
  - **Rejected alternative:** Kestrel's own request ids, timeouts, retries and peer choice on the sync channel. That is CW's resolver written again.
  - **Sync progress (owner):** the node's status is its CW metrics, served at `/metrics` by CW's runtime once PR 9's binary turns it on. The fetch adapter adds operations fetched, bytes fetched and the time of the last valid reply; the peer count is CW's own (`connected`, `blocked`; the resolver's fetch gauges).
- **D-2: serving is bounded by count, not per peer.**
  - At most 4 serves run at once across all peers: a counter in the producer. Beyond that, CW sends its error reply and the requester asks another peer.
  - This replaces C3. Per peer, CW's rate (16/s, burst 1, C1) still applies.
  - Each serve holds at most one reply of at most 1 MiB, so serving holds at most 4 MiB.
  - **Numbers (owner):** one peer's requests arrive at least 62.5 ms apart (16/s, burst 1), so it holds all 4 slots only while a serve lasts over 187.5 ms; the largest serve, about 330 disk reads and 1 MiB, takes about 38 ms on the minimum SSD. PR 10 measures it.
- **D-3: one constant fits every state reply in the 1 MiB frame.**
  - `FETCH_BATCH` becomes the largest n with CW's `max_response_size(n, OP_MAX)` plus the resolver's framing at most `SYNC_REPLY_MAX`. CW's bound is 122 proof digests per operation (32 bytes each) plus `OP_MAX` = 4,166 bytes, about 8,070 bytes per operation, so n ≈ 129, down from 1,024.
  - The value is a compile-time assertion, and both sides use it: the requester's CW `fetch_batch_size` and the server's cut. Y1's window limits follow from it (`BUFFERED_OPS_MAX`).
  - **Cost:** about 8 times more requests than real operations need.
  - **Rejected for now:** cutting by each reply's actual size, which needs a re-read loop in the server. Revisit if T13 or the characterization (PR 10) shows sync too slow.
- **D-4: Y3 fetches no finalizations below X in M1.**
  - X carries its own finalization (Y5 step 4). Marshal holds finalizations from X upward.
  - Nothing in M1 reads a finalization below the tip: P4 anchors at the published tip.
  - Fetching them would need a store outside marshal or a CW change (above). Y3's "fetches every finalization RT3 keeps", and the planned `backfill_recent_finalizations`, move to M2's public-node history.
- **D-5: who syncs in M1, and how a start chooses it.**
  - A member that lost its store and marshal's data, but kept its signer record and CW's vote journal. A member that lost its journal retires its key (signer K1 step 5), and cannot rejoin before M3's rotation.
  - The caller names the start: `Begin::Genesis` or `Begin::Sync`. The sim names it, and PR 9's `kestrel node start` gets `--sync` for the operator recovering a lost store.
  - **Rejected:** inferring sync from an empty store beside a record with `voted = 1`. It is implicit, and wrong for a member that has not voted yet.
- **D-6: sim-only retention constants for the pruned-floor cases.**
  - Production retention prunes only after 72,000 + 2¹⁸ heights.
  - Under the existing `test-utils` feature (owner: not reachable in a release build; CI's `release_has_no_test_utils` covers it unchanged, decision 0053), chosen per scenario when the sim opens a node:
    - `RT0_HEIGHTS` = 12,000, V2's window and the least R3 allows;
    - `PRUNE_PERIOD` = 512;
    - archive section = 256.
  - Those runs take about 25 minutes, as `m1_catch_up` does, and run nightly.
  - **Rejected:** proving the floor only in unit tests. 0033 names it in the sim.
- **D-7: network T6 narrowed to what CW does.** A malformed frame blocks its sender on votes, certificates and shards. On backfill and sync, CW's resolvers drop it unread. A spec correction; no code.

**Rules:** removed: Y1.5's retries and peer limit (2), C3's per-peer rule and deadline (2), Y3's finalization fetch (1). Added: the sync keys (1), the serving bound (1), and the start check that the synced finalization names X (0034's residual, already required). Net −2.

### Spec text this plan adds (lean style)

**Network C3, replacing it:** "A sync server serves at most 4 requests at once, from all peers together. Beyond them, or before its store opens, the request gets Commonware's error reply, and the requester asks another peer.
- Proved by: unit test `sync_serving_bounded`."

**Network, Channels table, sync row:** "Commonware resolver messages, keys `Offer`, `State`, `Pins`, `Blocks`; requests 1,024; replies 1,048,576 | 16/s".

**Network T6, replacing it:** "A peer over its rate is slowed by Commonware's rate limiter. A malformed frame on the votes, certificates or shards channel blocks its sender; on backfill and sync, Commonware's resolvers drop it."

**Storage Y1.5, replacing it:** "Peers are chosen, timed out, retried and, when a reply is refused in 1–4, blocked by Commonware's resolver (D-1). A refused reply is never corruption. A local storage error stops the sync."

**Storage Y3:** "It fetches every finalization RT3 keeps that a peer holds…" becomes "X carries its own finalization (Y5 step 4); M1 fetches none below X (decision 0053)."

**Storage Y6, last sentence:** "Finalizations, the wire frames, the request queue and a serving deadline are M1's, as P2–P3 are for proofs" becomes "Requests and replies are Commonware resolver messages on the sync channel (network C3). A state reply holds at most `FETCH_BATCH` operations, the most whose bound fits one sync frame."

**Storage Limits:**
- "Sync: operations per fetch" becomes `FETCH_BATCH`, about 129, from CW's bound.
- The "Sync: retries" row is removed.
- "Sync: per-request timeout" names the resolver's `fetch_timeout`.

**Execution AP6, appended:** "A synced entry whose finalization does not name the boundary block is corruption.
- Proved by: unit test `synced_finalization_names_the_boundary`; sim `m1_state_sync`."

## Global Constraints

- Hard rules unchanged:
  - no plaintext transport;
  - corruption stops the node;
  - network input never causes unbounded queues: the resolver's pending serves are bounded by C1's rates and D-2's count.
- Spawn through CW's runtime only.
- No `unwrap`, `expect` or `panic!` on network or disk paths.
- Files under about 500 lines.
- Run the sim jobs one at a time, never beside the PR suite.
- Review budgets: 8a and 8b are safety code (3 Codex rounds each); 8c is tests (1 round).
- Decision 0053 records D-1 to D-7 (written with the plan, #102).
- 0033's last line: when PR 8 merges, report whether Commonware has released #6030 and #6031.

## PR 8a: serving sync (`m1/pr8a-sync-serving`, about 350 lines)

### Task 1: the keys and the frame bound (`node::sync::key`)
- [ ] `Key` enum with CW's codec. Write a failing test first: `sync_keys_round_trip` and `largest_sync_reply_fits_the_channel`. The second builds the worst-case `State` reply (`FETCH_BATCH` operations of `OP_MAX` bytes, with CW's proof bound), the worst `Blocks` reply and the worst `Pins` reply, each in resolver framing, and checks every one is at most `SYNC_REPLY_MAX`.
- [ ] `FETCH_BATCH` from D-3 as a `const` with its assertion, in `kestrel-execution` beside `OP_MAX`.

### Task 2: the producer (`node::sync::serve`)
- [ ] Failing tests first: `sync_serving_bounded` (5 requests while the store is write-held: 4 wait, the 5th gets the error reply; all 4 are answered after release), `offer_needs_the_tips_finalization`, `blocks_reply_cut_to_fit`, `no_store_no_reply`.
- [ ] The `Producer`, the published-store slot (as `clients.rs` has) and the counter.

### Task 3: wiring (`node::engine`, `node::start`)
- [ ] The resolver engine on the sync channel, started in `start` before the store, with the consensus network's provider and blocker. The engine stops taking the sync channel. `channels_distinct_and_bounded` is unchanged.
- [ ] `engine_serves_sync` (an engine test): another member's offer, a state batch and a backfill response round-trip over the simulated channel.
- [ ] The spec text above; the crate README.

## PR 8b: the syncing node (`m1/pr8b-sync-start`, stacked, about 350 lines)

### Task 4: the fetch adapter (`node::sync::fetch`)
- [ ] Failing tests first: `refused_reply_blocks_the_peer` (a bad operation proof, a bad offer witness, a broken backfill chain: each server is blocked and another serves) and `state_source_over_the_resolver` (Y1's existing fixtures, run through the resolver over the simulated network).
- [ ] `Consumer` routing and the `Source` impl; QMDB `Feedback` mapped to `Outcome`.
- [ ] Sync progress metrics (D-1): `sync_progress_metrics` (operations, bytes and the last valid reply's time advance on a valid reply, not on a refused one).
- [ ] The Y1.5 rules D-1 deletes, with their tests.

### Task 5: `Begin::Sync` (`node::start`)
- [ ] Failing tests first:
  - `sync_start_opens_at_x`;
  - `offer_finalization_must_name_its_header`: refused, so the peer is blocked; it is never corruption;
  - `synced_finalization_names_the_boundary`: a stored entry naming another block gives `Stop::Corrupt` at start;
  - `sync_start_resumes_after_a_crash`: the handover's own crash points, through `start`.
- [ ] The start path: offer, then X, then `Handover` steps, then G4, then the usual start.

## PR 8c: sync in the sim (`m1/pr8c-sync-sim`, stacked)

### Task 6: `m1_state_sync` (`sim/src/scenarios/m1_state_sync.rs`)
The member that syncs keeps its signer record and vote journal; its store and marshal partitions are removed (D-5). After the handover it must vote, store and finalize a later block. In the PR suite:
- [ ] **Young chain** (Y4): b = 0, s = 0.
- [ ] **A maximum-size reply:**
  - a member the sim drives answers `State` requests with a resolver frame of exactly `SYNC_REPLY_MAX` bytes (valid framing, invalid content);
  - the syncing node decodes it, refuses it and blocks that member, and the sync completes from the others;
  - a frame one byte larger is dropped by the transport.
- [ ] **A kind-1 finalization naming another header:** the stored entry is rewritten to name another block, and the restart halts with `Stop::Corrupt`. Also, an offer whose finalization names another header blocks its peer and does not halt.
- [ ] **Restarts before and after marshal installs X** (AP6's named sim proof).

Nightly, under D-6's short retention (`test-utils`, per scenario):
- [ ] **Sync at the exact pruned floor:** finalization is held when the tip reaches floor + 12,000, so X's b equals the peers' archive floor and the state's s their sync boundary.
- [ ] **Decision 0034, residual 1:** sync replies for X's block are held until peers prune past X. The node waits, neither halting nor finalizing, and a sync to a newer X succeeds.

### Task 7: the flood scenario gains the sync channel (`m1_clients.rs`, `m1_flooded_peer`)
- [ ] Member 3 floods the sync channel too, with:
  - undecodable frames at the channel limit, which are dropped (D-7);
  - valid `State` and `Blocks` requests at the channel's rate.
- [ ] Assertions:
  - the others keep finalizing and serving proofs;
  - every member's serves in flight never exceed 4 (a gauge);
  - an honest member's sync request in the same window is served.

## Not in PR 8
- Choosing X among several peers' offers (by height or quorum): M1 takes the first verified offer.
- Finalizations below X (D-4: M2).
- Public nodes syncing (M2), committee changes during a sync (M3).
- The devnet's `--sync` flag (PR 9).
