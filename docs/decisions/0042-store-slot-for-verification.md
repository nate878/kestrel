# 0042: one store slot for verification, newest view first

Date: 2026-12-14
Status: accepted (owner, 2026-12-14, on 6a's Codex round-3 High)

## Context
6a's store writer serves requests under the store's write lock, in arrival order (execution AP3). Codex round 3 found that nothing bounds the verifications waiting on that lock.
- **CW keeps dropped verifications alive.** CW's coded marshal keeps a deferred verification running after Simplex drops its receiver (`marshal/coding/marshaled.rs:1004-1013`). Its gate is dropped only when a finalization passes its round, a certification claims its round for another block, or its epoch retires (`marshal/application/gates.rs:159-203`). In a finality stall, only the claim applies.
- **So a backlog grows in a stall.** During a finality stall, about one verification a view stays alive. In arrival order, the current view's verification would wait behind all of them.
- **That is F6's self-sustaining stall.** Certification past its timeout means a nullification, and with no finalization the backlog keeps growing.
- **Old views can't just be dropped.** Simplex still certifies notarized views below its current view (`simplex/actors/voter/actor.rs:1285-1303`, `certify_candidates`). Only a view at or below the finalized view no longer needs its verification: marshal prunes the gate, and Simplex prunes the view.

The owner chose a bound in the application's `verify` (option 1). The requirement: a current-view verification must never wait behind stale ones.

## Decision
- **Rule (execution AP7):** the store writer (`node::store::StoreTask`) runs certifications and builds through `node::gate::Gate`. Each request carries its round's view.
  - It has one slot, handed to the newest waiting view first, with equal views in arrival order.
  - The slot moves into the request's store task with the write lock, and is freed only when the work ends. A caller that is dropped or aborted never frees it early (6b Codex round 1).
  - A request at or below the finalized view (marshal's `Update::Tip`) never runs. This is checked on arrival, while waiting, and again when the request starts under the lock. `verify` then stays pending.
  - A waiter that is dropped removes its own entry, so the waiting map holds only live requests: CW's live deferred verifications, at most.
  - The slot is never held while marshal's ancestry is read or the clock is awaited.
  - Deliveries and pruning do not use it, and keep the lock's arrival order. Marshal bounds deliveries with `max_pending_acks`.
- **Why one slot:** the store serves one request at a time (AP3). A second slot only puts a second verification into the store lock's arrival order, where the current view can wait behind it.
  - **Measured** (`current_view_never_waits_behind_stale`, deterministic time): 16 stale sibling verifications wait when the current view's arrives, and each costs one block at the sim's near-cap 33 ms (decision 0037).

    | Slots | Current view's latency |
    | ---: | ---: |
    | 1 | 56 ms |
    | 2 | 90 ms |
    | 4 | 160 ms |
    | unbounded (arrival order) | 580 ms |

  - With one slot, the latency is at most the one store call already running (a delivery included) plus its own, whatever the backlog or the cancellations, against the 1.5 s certification timeout (consensus O-C6).
  - These figures assume calls that each execute one block. A call already running that rebuilds a deep path (F6's restart case) adds its own time, but it is the same path the current view's block needs.
  - Every stale verification still certifies once nothing newer waits.
- **The sim proof:** `m1_stall_recover` checks that certification latency stays under the timeout during and after the stall. It lands when the sim drives the real node (PR 6e, plan Task 7, Step 3).

## Alternatives considered
- **More slots:** each one adds one store call to the current view's worst case (table above), with no throughput gain, since the store is serial.
- **Dropping verifications far below the current view:** Simplex may still certify those views, and a hung certification there could stall the chain.
- **A cap on all verifications:** a cap can deadlock for good (F6).
- **Patching CW** to stop dropped verifications: recorded as F6's O5, with an upstream issue draft. Kestrel keeps the gate either way.
- **The gate in the application** (6b's first version): a cancelled caller freed the slot while its store work still ran, so a stale request could take it (6b Codex round 1, High). Moving it into the writer deleted the application's three gate calls.

## Consequences
- **Rules:** one rule added (AP7). Deleting instead could not work: the backlog is CW's, and the store is serial by design (AP3).
- **Memory:** the backlog's memory stays CW's (F6, O5). The gate holds one oneshot sender a waiter, and pruning at finalization drops them.
