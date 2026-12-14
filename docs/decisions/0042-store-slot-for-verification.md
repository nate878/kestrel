# 0042: one store slot for verification, newest view first

Date: 2026-12-14
Status: accepted (owner, 2026-12-14, on 6a's Codex round-3 High)

## Context
6a's store writer serves requests under the store's write lock, in arrival order (execution AP3). Codex round 3 found that nothing bounds the verifications waiting on that lock.
- **CW keeps dropped verifications alive.** CW's coded marshal keeps a deferred verification running after Simplex drops its receiver (`marshal/coding/marshaled.rs:1004-1013`). Its gate is pruned only by a finalization (`marshal/application/gates.rs:194-203`).
- **So a backlog grows in a stall.** During a finality stall, about one verification a view stays alive. In arrival order, the current view's verification would wait behind all of them.
- **That is F6's self-sustaining stall.** Certification past its timeout means a nullification, and with no finalization the backlog keeps growing.
- **Old views can't just be dropped.** Simplex still certifies notarized views below its current view (`simplex/actors/voter/actor.rs:1285-1303`, `certify_candidates`). Only a view at or below the finalized view no longer needs its verification: marshal prunes the gate, and Simplex prunes the view.

The owner chose a bound in the application's `verify` (option 1). The requirement: a current-view verification must never wait behind stale ones.

## Decision
- **Rule (execution AP7):** `verify` and `propose` reach the store through `node::gate::Gate`.
  - It has one slot, handed to the newest waiting view first.
  - The slot is held for the store call alone, never while marshal's ancestry is read.
  - A verification at or below the finalized view (marshal's `Update::Tip`) never takes it, and stays pending.
  - Deliveries do not use it; marshal bounds them with `max_pending_acks`.
- **Why one slot:** the store serves one request at a time (AP3). A second slot only puts a second verification into the store lock's arrival order, where the current view can wait behind it.
  - **Measured** (`current_view_never_waits_behind_stale`, deterministic time): 16 stale sibling verifications wait when the current view's arrives, and each costs one block at the sim's near-cap 33 ms (decision 0037).

    | Slots | Current view's latency |
    | ---: | ---: |
    | 1 | 56 ms |
    | 2 | 90 ms |
    | 4 | 160 ms |
    | unbounded (arrival order) | 580 ms |

  - With one slot, the latency is at most one store call already running plus its own, against the 1.5 s certification timeout (consensus O-C6), whatever the backlog.
  - Every stale verification still certifies once nothing newer waits.
- **The sim proof:** `m1_stall_recover` checks that certification latency stays under the timeout during and after the stall. It lands when the sim drives the real node (PR 6e, plan Task 7, Step 3).

## Alternatives considered
- **More slots:** each one adds one store call to the current view's worst case (table above), with no throughput gain, since the store is serial.
- **Dropping verifications far below the current view:** Simplex may still certify those views, and a hung certification there could stall the chain.
- **A cap on all verifications:** a cap can deadlock for good (F6).
- **Patching CW** to stop dropped verifications: recorded as F6's O5, with an upstream issue draft. Kestrel keeps the gate either way.

## Consequences
- **Rules:** one rule added (AP7). Deleting instead could not work: the backlog is CW's, and the store is serial by design (AP3).
- **Memory:** the backlog's memory stays CW's (F6, O5). The gate holds one oneshot sender a waiter, and pruning at finalization drops them.
