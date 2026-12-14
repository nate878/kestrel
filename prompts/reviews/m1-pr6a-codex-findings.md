# M1 PR 6a: Codex findings

## Round 1 (reject; `m1-pr6a-codex-r1.md`, output `m1-pr6a-codex-r1-output.md`)

| # | Severity | Finding | Verified | Action |
| --- | --- | --- | --- | --- |
| 1 | High | `Block::new` did not bind the body to the header. The digest names the header alone, so CW's trusted fetch path (`marshal/coding/types.rs:318-350`) could carry other transactions, or another canonical context, under the same digest. | Yes. | Fixed with no new rule: execution's `bind` is split, and its body items (`tx_root`, and the context: empty for genesis, `context_digest` otherwise) become `bind_body`, which `Block::new` also runs. Test `body_bound_to_its_header` (another transaction list, and another canonical context, under the same header); without the call it fails. |
| 2 | High | `QUEUE = 64` did not cap the store task's queue: a `futures` sender clone gets one guaranteed slot, and `ask` cloned one per call. | Yes (futures `mpsc` semantics). | Fixed: CW's re-exported bounded `mpsc` (tokio's), and a caller reserves its place before it builds its request; a caller cancelled while waiting takes none. Tests `queue_never_exceeds_its_bound` (the worker stalled, 3 × 64 callers each cancelled after one poll) and `queued_callers_see_the_stop` (a queued caller gets `Fatal`, the handle resolves with the error, the slot is empty). |
| 3 | Medium | The sim's charge counted work the store skipped. | Yes. | Fixed: nothing is charged for a missing parent, a foreign branch or a wrong height (as `sim/src/coded/certify.rs`), or for a delivery gap. A build is charged 2 (execute, then certify, D-3); a rebuild from the cache is the same, stated as an upper bound. `charge_counts_executed_blocks` covers the missing parent and the gap. |
| — | Tests | The length bound before the body; genesis's full commitment. | — | Added `length_bound_before_the_body` (the error is `InvalidLength`) and `genesis_commitment_is_consensus_genesis` (with `Block::genesis_commitment`, which 6d uses for Simplex's floor). The feature-gated charge test runs in CI from 6e, when the sim enables `kestrel-node/test-utils`. |

Genesis's zero `context_digest` is not added to `bind_body`: the store's `bind` does not check it either, and one rule serves both.

## Round 2 (reject; `m1-pr6a-codex-r2.md`, output `m1-pr6a-codex-r2-output.md`)

**Stopped under process rule 3:** this is the second High in a row on the store task's queue. Nothing from this round is patched. The simpler design below goes to the owner.

| # | Severity | Finding | Verified | Action |
| --- | --- | --- | --- | --- |
| 1 | High | A caller can hang after a fatal store error. A permit granted before the worker exits can send after `Rx::drop` has closed and drained the channel, and that request's reply sender then stays queued for as long as any sender lives. | Yes: tokio 1.54.1, `sync/mpsc/bounded.rs:1721-1730` (`Permit::send` does not check for closure) and `chan.rs:503-530` (`Rx::drop` drains once). The node stops on `Fatal` anyway, but the hang is real. | Not patched (rule 3). Proposed redesign below. |
| 2 | Medium | Genesis's body is not checked against protocol: `bind_body` accepts a non-zero `context_digest` with an empty context, and a non-empty transaction list with a matching root, at height 0. | Yes. | Not patched yet. Proposal: `Block::new` refuses height 0; `Block::genesis` alone makes genesis, from the genesis file's bytes the store was created from. |
| 3 | Medium | The charge differs from the old sim's at the edges: a cached rebuild is charged 2, and a committed target with extra ancestry is charged. | Yes. | Not patched yet. Proposal: the store counts its own executions under `test-utils`, and the charge uses that count instead of a probe. |
| 4 | Low | README: the ancestry is cloned before reserving; a clean shutdown returns `Ok`. | Yes. | Disappears with the redesign. |

### Proposed simpler design (for the owner)
No channel and no worker loop.
- The caller awaits the store slot's write lock as an owned guard. The slot is `proofs::Shared`; CW's `AsyncRwLock` is tokio's, which hands out the lock in FIFO order (`sync/rwlock.rs:41-43`), so requests are served in arrival order.
- Once the guard is held, the caller spawns the work as a task (`Spawner`), with the guard and a oneshot reply. From then on, dropping the caller drops only the reply's receiver, and the work completes (requirement 2). A caller dropped while still waiting for the lock never started any work.
- A store error leaves the slot empty and fires the node's stop signal. Every later request finds the slot empty under the lock and gets `Fatal` at once. A reply sender is owned by its own task, so no request can be stranded.
- **Rules removed:** `QUEUE`, the reservation rule and the worker's loop and shutdown.
- **Rules added:** none. The number of requests in flight is bounded by their callers: CW's verifications and proposals, and marshal's `max_pending_acks`.

### Owner decision (2026-12-14) and the fixes
The redesign is approved, with both Medium fixes. The owner adds that each request's work is spawned from a long-lived context held by the handle (the node's root context), never the caller's, because CW aborts a task's children when it ends (#68's first High). Round 3 is 6a's last.
- **Redesign:** `StoreTask::new` holds the node's context. `ask` awaits the slot's owned write lock, then, with no await in between, spawns the work under `context.child("store_request")`. A store error leaves the slot empty and fires a one-shot stop signal.
  - **Removed:** `QUEUE`, the reservation, the worker loop and its shutdown, the task `Handle`, and `queue_never_exceeds_its_bound`.
  - **Tests:** `worker_outlives_an_aborted_request`, ported from the sim (a caller aborted mid-charge; the work keeps the lock for the whole charge, then the store holds the block), and `store_error_stops_the_store` (a waiting caller gets `Fatal`, the signal fires, the slot is empty, and a later request is `Fatal` without waiting). Run with the work inline in the caller, `store_work_outlives_its_request` and `worker_outlives_an_aborted_request` both fail.
- **Medium 2, genesis:** marshal archives genesis and decodes it again at restart (`marshal/core/actor.rs:305-337`), so `Block::new` keeps height 0. It now refuses a genesis with transactions or a non-zero `context_digest`. Test `genesis_body_is_protocols` covers `new` and `genesis`, and fails without the check. The framed decode path for a body substitution is in `body_bound_to_its_header`.
- **Medium 3, charge:** `Store::executions` (in tests and under `test-utils`) counts the ledger's runs: a certification's blocks not held, and the leader's fill. The probe is deleted. `charge_counts_executed_blocks` now runs in every test build and covers early refusals, a delivery gap, the cache, a cached rebuild (charged 1) and a committed target with ancestry (charged 0).
