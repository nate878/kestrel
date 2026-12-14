# 0047: the engine's marshal archives, start, channel limits and panics (M1 PR 6d)

Date: 2026-12-14
Status: accepted (owner, 2026-12-14, after 6d's Codex rounds 1–2: points 1, 5 and the votes burst; points 3 and 4's limits decided by Claude on the owner's standing instructions. Point 2, the owner's lean for PR 8 built now because point 1 needs it, approved by the owner with AP6's text on 2026-12-14)

## Context
6d builds `node::engine` from the sim's coded node (plan Task 6). Codex rounds 1 and 2, and the owner's answers, settled five points:
- **Marshal's archives.** The template keeps CW's coding-harness values: immutable finalized archives, never pruned, with 10 heights per ordinal section and 10 views per cache section. CW keeps every section of a journal open (STATUS F4). That breaks decision 0041 D-4's file budget within hours, and the disk grows with the chain, though B4 needs only RT3's hour. The owner: marshal's archives must be bounded in M1.
- **Genesis after pruning.** Marshal's `Start::Genesis` needs the genesis block. Once marshal and the store have pruned height 0, and after any state sync, no copy is left (Codex round 1, High).
- **C1's drop**, when CW's engines, not Kestrel, take frames from the consensus channels.
- **Burst 1 on votes.** CW's sender drops a message to a peer still inside its rate interval (`p2p utils/limited.rs` `check`), so a second own vote to one peer within 3.9 ms would be lost.
- **Commonware's panics.** Pinned CW's marshal (genesis anchor put and sync) and Simplex's voter (journal open and replay) `expect` on disk errors (Codex rounds 1–2, High).

## Decision
1. **Marshal's finalized archives are CW's prunable archives** (`commonware-storage archive/prunable`; marshal implements its store traits for them, `marshal/store.rs:343`, `398`; no CW patch).
   - **Sections:** 4,096 heights. Pruned to b, they keep about 20 sections, two files each, per archive.
   - **Pruning:** every 60 s the engine asks marshal to prune below b = committed − `RT0_HEIGHTS`, the store's own rule (B4). Marshal ignores a height above its processed one and keeps its newest finalization at or below it (`marshal/core/mailbox.rs` `prune`).
   - **Disk:** at most about 76,000 blocks, 72,000 plus one section.
   - **The cache:** sections of 256 views. A stall of F6's measured depth (1,378 blocks above the last finalization) keeps about 6 open per cache archive.
2. **Marshal's start uses CW's floor start** (AP6; the owner's lean, "marshal's native sync start").
   - **From a finalization:** `Start::Floor` at the newer of the synced entry's finalization and marshal's newest finalization at or below committed − `max_pending_acks` (4), else at or below committed (`archives::floor_height`).
   - **At or below its processed height,** CW leaves a floor as it is (`marshal/core/actor.rs` `apply_floor`, the "at or below existing" branch), so an ordinary restart resumes from marshal's own position. Marshal's durable processed height is at least committed − 4 (G5).
   - **Above it** (only when no finalization lies below committed − 4): marshal resumes delivery at the floor, which the store has already committed, and G5 step 1 accepts it again. But `apply_floor` then prunes every finalized block below the floor (`prune_after_floor`), so this is kept to that case (Codex 6d round 3, Medium).
   - **Genesis** is marshal's start only on a fresh node, with no finalization anywhere. It is read from marshal's height-0 block, else the store's retained header, and a fresh node holds both. So no restart needs a pruned genesis, and no retention exception is needed.
   - **Simplex's floor** is unchanged: the newer of marshal's newest finalization and the synced entry's.
3. **C1's drop:** `channels::Framed` wraps each consensus receiver and drops a frame over the channel's limit before CW's codec sees it.
4. **The limits** come from CW's helpers at n = 127 (`channels::Limits::compute`), pinned in `message_limits_cover_every_kind`:

   | Channel | Limit (bytes) |
   | --- | ---: |
   | votes | 2,620 |
   | certificates | 315,628 |
   | resolver | 315,642 |
   | backfill (`MAX_MESSAGE`) | 1,364,224 |
   | shards | 524,508 |

   **The votes burst is 3**, a member's own votes in one view (owner). C2's queued input is then (3 + 7) × 23 × 1,364,224 = 313,771,520 B, within 320 MiB.
5. **Commonware's panics stop the node** (owner). The code rule against `unwrap`, `expect` and `panic!` covers Kestrel's own code.
   - **Neither runtime catches task panics:** `catch_panics` defaults to false in both. A task panic then ends `Runner::start` with it, and the process exits; no half-running node is left.
   - **Proved by:** `runtimes_do_not_catch_task_panics`, `tokio_task_panic_stops_the_process` and `engine_task_panic_stops_the_runtime` (a floor finalization that does not verify, checked by CW inside the engine; the test fails with `catch_panics` on).
   - **Upstream:** a low-priority issue draft is in `docs/research/cw-expect-on-disk-errors-issue.md`.

## Alternatives considered
- **Keeping the harness's immutable archives,** or immutable with larger sections: unbounded disk and files.
- **Keeping the genesis block outside retention** (one retention exception): not needed once marshal starts from its own floor.
- **`Start::Floor` at marshal's newest finalization of any height:** it could skip blocks above the store's committed height.
- **Leaving C1's drop to CW's decoders:** they decode an oversized frame before refusing it.
- **A CW patch so marshal and the voter return disk errors:** the process stops either way; an upstream issue instead.

## Consequences
- **Rules changed:**
  - execution AP6: marshal's start;
  - consensus B4: marshal's pruning;
  - network C2: the votes burst;
  - root `CLAUDE.md`: the code rule's scope.
- No rule is removed. `engine_config_is_pinned` moves from the sim to `kestrel-node`.
- **For PR 8:**
  - **A synced node's restart** is covered by point 2: marshal archived X's finalization when it installed the floor. `m1_state_sync` checks it, including restarts after X + 2.
  - **Marshal's backlog above a stalled delivery** (Codex 6d round 3, Medium): while a gap blocks delivery, marshal keeps archiving later finalized blocks, and pruning follows the committed height, so that backlog is unbounded. PR 8 bounds it and hands such a node to state sync.
- **For 6e:** the sim registers its channels with `channels::quota`, and a healthy run drops no own vote at the sender's rate limit.
- **For PR 9:** the binary builds CW's tokio runtime without enabling `catch_panics`.
