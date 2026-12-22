# 0042: the store writer stays first in, first out; its throughput premise

Date: 2026-12-14
Status: accepted (owner, 2026-12-14: option (a) after 6b's Codex round 2; the premise restated after round 3; the setup check approved and the walk back to polling after round 4, with decision 0044); the sentence on cancelled certifications replaced by decision 0056 (owner, 2026-12-21)

## Context
6a's store writer serves requests one at a time, in the order they take its write lock (execution AP3). 6a's Codex round 3 found that nothing bounds the verifications waiting on it.
- **CW keeps dropped verifications alive.** CW's coded marshal keeps a deferred verification's task running after Simplex drops its receiver, then keeps its result in a gate (`marshal/coding/marshaled.rs:1004-1013`). The gate goes only when a finalization passes the round, a certification claims the round, or the epoch retires (`marshal/application/gates.rs:159-203`). That is F6's O5.
- **The owner's requirement:** a current-view verification must not wait behind stale ones, which could recreate F6's self-sustaining stall.

6b tried a scheduling slot in front of the writer, newest view first, in two forms. Each drew a routing High (rounds 1 and 2), and the owner chose to delete it. Round 3 then found the first statement of the premise wrong: the leader's build executed each block twice, and delivery's commits and bursts were not counted.

## Decision
- **No scheduling.** The writer stays 6a's reviewed first-in-first-out writer.
- **The leader executes once** (owner; decision 0038's D-3 amended).
  - The build fills the block through the ledger's step-by-step execution, the same path certification uses: `execute` is `Execution::new`, `push` for each transaction, then `finish`, and a refused `push` changes nothing.
  - That executed form is handed to certification as the block's ledger run (`Store::certify_built`). Every other certification check still runs: binding, BV1 against the parent, V2, the bounds, and staging with every root checked.
  - The block is then held as certified, so the leader never proposes a block its own store would refuse (`build_executes_once`).
- **The premise:** the writer's full work per view stays under 50% of the real view time under load, at maximum load. That is every build, verification and delivery commit, with its syncs.
  - **Measured** (`sim::measure::writer::writer_work_per_block`, real files; i5-13600K; the dev profile with the workspace's crates at opt-level 3, and the dependencies and `kestrel-crypto` at opt-level 2 through the root `Cargo.toml`'s package overrides; the run line is in the module's doc). Each block holds 392 minimum-size transfers, the most that fit, each with its signature checked. The average member builds one view in 7, certifies the rest, and commits one block a view. The view under load is 0.3 s (STATUS). This is a steady-state estimate: five blocks in sequence, with no bursts and no replays after a restart. 6e's run checks the premise under load.

    | Files | Block | build ms | certify ms | deliver ms | writer per view | busy at 300 ms |
    | --- | --- | ---: | ---: | ---: | ---: | ---: |
    | RAM (tmpfs) | full | 114.0 | 111.4 | 2.6 | 114.4 ms | 38% |
    | RAM (tmpfs) | empty | 0.2 | 0.1 | 0.1 | 0.2 ms | 0% |
    | one consumer QLC SSD, btrfs (an observation, not a pass bar) | full | 114.2 | 111.5 | 34.6 | 146.5 ms | 49% |
    | the same drive | empty | 0.3 | 0.1 | 32.4 | 32.6 ms | 11% |

  - The target holds on this machine, with little margin on the drive: 49% against 50%.
  - The work is the ledger's signature checks, about 0.28 ms a transfer, and on the drive the commit's syncs, about 33 ms.
  - **An option for the owner** if friends' machines miss the target: check a block's transfer signatures in parallel. A signature check is pure, so the result is the same; that is what the ledger needs.
- **The sim's proof** (6e, `m1_stall_recover`, with the real node). The sim charges the measured costs: 112 ms for each block the store executes, and 35 ms for each delivery commit.
  - The scenario counts every certification that misses its view's deadline. The deadline is Simplex's certification timeout (1.5 s), armed at view entry (`simplex/actors/voter/state.rs:393-405`). A certification cancelled before it finishes counts as a miss.
  - **Pass bar:** no misses for the members that stay up, during the stall or after it lifts.
  - **The restarted member** may miss only from its restart until 10 s after its first certification completes. That covers its rebuild of the path above its committed block and the queue behind it; the scenario reports the window it used.
- **The ancestry walk polls, bounded.** While it waits on marshal it looks at the store every 50 ms: a commit, or a certification that caches the missing state at the same height, ends the walk early. Marshal keeps at most 16 verifications alive (decision 0044), so at most 16 walks poll. A change signal from the writer was tried and dropped: it woke every walk on every request (6b round 4).

## Alternatives considered
- **A slot in the application, newest view first:** a cancelled caller freed it while its store work still ran (6b round 1, High).
- **A slot in the writer:** an older request could take it, then queue behind a delivery on the lock (6b round 2, High). Fixing that means picking the request when the store is free, which brings back the worker loop 6a deleted after its own queue Highs.
- **Dropping verifications by distance below the current view:** Simplex still certifies notarized views below its current one (`simplex/actors/voter/actor.rs:1285-1303`).
- **Judging the premise against the 50 ms minimum spacing:** too strict. The spacing bounds one branch's timestamps, not the view time under load (owner).

## Consequences
- **Rules:** a planned rule (AP7) is deleted. AP1 now names the single execution.
- **O5 is bounded** by Patch 7: at most 16 live verifications (decision 0044); the upstream issue is still to file.
- **Added:** `Store::holds` (memory only), for AP5's walk.
- **The setup check** (STATUS; decided by Claude on the owner's instruction, 2026-12-14). The owner's earlier figure, about 25 ms for one maximum-block execution against the 50 ms spacing, was set before this measurement, and this machine takes 112 ms. The check therefore measures the writer's per-view work for a maximum block (certify plus a delivery commit) on the machine. It warns above 150 ms, half the loaded view time, and refuses above 300 ms (approved by the owner, 2026-12-14).
