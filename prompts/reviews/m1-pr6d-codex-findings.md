# M1 PR 6d: Codex findings and dispositions

## Round 1 (reject; output `m1-pr6d-codex-r1-output.md`)

| # | Severity | Finding | Disposition |
| --- | --- | --- | --- |
| 1 | High | After a state sync, a restart once X + 2 commits needs genesis, which neither marshal (started from X) nor the store (b … X) holds. | Confirmed. Not reachable in M1 before PR 8: `Running::synced` is set only by Y5. In 6d it ends in `Stop::Corrupt`, a safe stop. The fix needs the owner: keep genesis out of retention's reach, or start marshal from a finalization at or below its processed height. Recorded in decision 0047 (Consequences), STATUS (owner items) and the plan as a PR 8 requirement. |
| 2 | High | Engine shutdown incomplete: pause and delivery were siblings of the returned task, and marshal's and the shard engine's exits were not watched. | Fixed. Pause and the application (with its delivery task) are now spawned inside the engine task. The task ends with a `Stop` when delivery, marshal, the shard engine or Simplex ends. Test: `engine_starts_and_restarts_from_genesis` now checks that no task under the run's context is still running after an abort; it failed on the old engine. Store requests already sent finish under the writer's context (AP3), as documented in the code. |
| 3 | High | CW's genesis-anchor write and journal open/replay use `expect`, and Simplex asserts the floor. | No change. These are pinned Commonware internals. With `catch_panics` false, a task panic stops the process (root `CLAUDE.md`, Spawner rule), which is "corruption stops the node". The no-`unwrap` rule covers Kestrel's code, and the engine's own disk reads return `Stop`. The floor comes from marshal's archive (verified when archived) or the synced entry (verified at sync). A failed `verify` would stop the process at the assertion. |
| 4 | Medium | The archive sizes slow F4's growth but do not bound it; the freezer keeps key and value sections open. | Folded into decision 0047's owner item on marshal pruning, with the figure (about 338 section pairs a day at full load). |
| 5 | Low | The plan named APIs that do not exist; the channel docs claimed registration the caller does; "1,378-view stall" should be "1,378 blocks". | Fixed: plan Task 6, the `channels` doc, decision 0047 and the engine constant's doc. |

Missing tests named by Codex:
- A restart after sync: PR 8 (finding 1).
- Abort during delivery and independent exits: the abort is covered (finding 2); exits of CW's actors are 6e's.
- Injected archive corruption and startup I/O failures: unverified at the unit level; 6g's fault points.
- Real boundary frames: the largest vote, notarization and finalization are encoded in `message_limits_cover_every_kind`.

## Round 2 (reject; output `m1-pr6d-codex-r2-output.md`)

Finding 2 of round 1 confirmed resolved. Finding 3's fail-stop claim confirmed.

| # | Severity | Finding | Disposition |
| --- | --- | --- | --- |
| 1 | High | `engine` admitted `Config::genesis`'s committee under `running.chain_id` without checking it is that chain, so another valid genesis with the same keys and different weights would set the frozen stake. | Fixed: the engine refuses a genesis whose chain ID is not `running.chain_id` (`Stop::OtherChain`) before opening anything. Test `engine_refuses_another_genesis` (same keys, one weight 110): it failed before the fix. |
| 2 | High | Pinned CW's marshal anchor put/sync and the voter journal's open/replay use `expect`; the root `CLAUDE.md` code rule has no vendor exception. | **Stopped for the owner** (process rule 3: a High in the same area in rounds 1 and 2). The process stops either way (`catch_panics` false), so the hard rule "corruption stops the node" holds. The open question is whether the code rule's "no `unwrap`, `expect` or `panic!`" covers pinned Commonware code. If it does, the fix is a CW patch: marshal's `init` and the voter's journal start would return errors (consensus spec, owner approval), or an upstream issue. |

Missing tests named by Codex: independent exits of each component (6e), store consistency after an abort during delivery (AP3's `store_work_outlives_its_request` covers the writer; 6f's `m1_catch_up` kills between `deliver` and the acknowledgement), and injected anchor and journal failures (with finding 2's decision).
