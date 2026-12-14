# 0042: the store writer stays first in, first out; its throughput premise

Date: 2026-12-14
Status: accepted (owner, 2026-12-14, option (a) after 6b's Codex round 2)

## Context
6a's store writer serves requests one at a time, in arrival order (execution AP3). 6a's Codex round 3 found that nothing bounds the verifications waiting on it.
- **CW keeps dropped verifications alive.** CW's coded marshal keeps a deferred verification running after Simplex drops its receiver (`marshal/coding/marshaled.rs:1004-1013`). Its gate is dropped only when a finalization passes the round, a certification claims the round, or the epoch retires (`marshal/application/gates.rs:159-203`). That is F6's O5.
- **The owner's requirement:** a current-view verification must not wait behind stale ones, which could recreate F6's self-sustaining stall.

6b tried a scheduling slot in front of the writer, newest view first. It took two forms: in the application, then in the writer. Each drew a routing High in review: a cancelled caller freed the slot early (round 1), and an older request could hold the slot while it queued behind a delivery (round 2). The owner asked whether the scheduling is needed at all.

## Decision
- **No scheduling.** The writer stays 6a's reviewed first-in-first-out writer. AP7, the slot, the `Stale` answer and the views on `certify` and `build` are deleted.
- **Why it is not needed: the premise.** Executing one maximum-size block takes well under the 50 ms block spacing (BV1, BP1). It measured 33 ms near the cap on the development machine, in release (decision 0037).
  - A deferred verification competes for the store only until it certifies. After that, CW keeps the finished task (O5's memory), but it no longer waits.
  - Each proposal needs at most one block executed, because its path is held since O2 removed repeated rebuilds. Proposals arrive at most one a view, at least 50 ms apart.
  - So the store's load stays at most about two-thirds, and the current view waits behind a short queue.
- **Where a queue forms.** Only behind a long store call, such as F6's restart rebuild (about 6 s for 181 blocks). The restarted member then misses views while it drains its queue, and the other members carry the chain. It does not sustain itself unless more than f members restart while the chain runs.
- **The proof:** 6e's `m1_stall_recover` asserts that certification latency stays under the 1.5 s certification timeout during and after the stall, the restarted member included. If it ever fails, the scheduling is reconsidered with that evidence.
- **The premise on slower machines:** STATUS tracks it for M2 and M5. Measure maximum-block execution on the testnet friends' machines. `kestrel validator setup` warns, or refuses, above about 25 ms, a 2× margin against the spacing.

## Alternatives considered
- **A slot in the application, newest view first:** a cancelled caller freed it while its store work still ran (6b round 1, High).
- **A slot in the writer:** an older request could take it, then queue behind a delivery on the lock (6b round 2, High). Fixing that means selecting the request when the store is free, which brings back the worker loop 6a deleted after its own queue Highs.
- **Dropping verifications by distance below the current view:** Simplex still certifies notarized views below its current one (`simplex/actors/voter/actor.rs:1285-1303`).

## Consequences
- **Rules:** none added. A planned rule (AP7) is deleted.
- **What stays open:** the memory of CW's live deferrals during a stall is O5, upstream (`docs/research/cw-dropped-verification-issue.md`).
- **One store read is added:** `Store::holds`, so the ancestry walk stops at the first held ancestor (AP5).
