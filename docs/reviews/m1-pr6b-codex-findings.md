# M1 PR 6b: Codex findings

## Round 1 (reject; `m1-pr6b-codex-r1.md`, output `m1-pr6b-codex-r1-output.md`)

**Stopped under process rule 3:** this is the third High in a row on how requests reach the store (6a round 2: the queue; 6a round 3: the verification backlog; 6b round 1: the gate). Nothing is patched. The simpler design below goes to the owner.

| # | Severity | Finding | Verified | Disposition |
| --- | --- | --- | --- | --- |
| 1 | High | The slot can move on while store work it admitted is still running. The permit lives in the caller's future around the store call (`app.rs:190-192`, `251-257`, `264`). A caller cancelled mid-call (a proposal Simplex drops) releases the slot while 6a's detached task still writes, so a stale waiter takes it and queues behind that work, and the current view then waits behind both. A permit handed to a waiter whose view is finalized before it dispatches is also not rechecked. | Yes. | Proposed redesign below. |
| 2 | High | The waiting map grows during a finality stall. Part is CW's (one live deferred verification a view, O5, which option 1 accepted); part is Kestrel's (a cancelled `acquire` leaves its entry until a release or a finalization). | Yes for both parts. | Kestrel's part: a waiter removes its entry when dropped, so the map mirrors CW's live tasks exactly. CW's part stays O5, for the owner. |
| 3 | Medium | AP4, AP5 and BV2 are checked before waits that can outlast them: the gate, the writer, the ancestry suffix. BV2 is not rechecked before answering. | Yes. | Recheck the pause and gap at store dispatch and between ancestry reads, and BV2 before returning true. |
| 4 | Medium | AP5 reads past a cached ancestor (the store's `Missing.from` is always committed + 1), and a tip that moves during the fetch leaves the old target driving the walk. | Yes (`store/commit.rs:156-185`). | Retry the store after each block read rather than reading down to `from` first. The store stops at the first held ancestor, so the reads stop there too. |
| 5 | Low | O5's draft and decision 0042 overstate CW's lifecycle: gates are also dropped on claim and on epoch retirement (`gates.rs:159-181`), and `min_active` follows finalization, so the draft's suggested fix (cancel below `min_active`) does nothing in a stall. | Yes. | Correct the draft and the decision's wording. |

### Proposed simpler design (for the owner)
Put the priority in the store writer, the one place every store call already passes, and delete the gate calls from `App`.
- `StoreTask`'s `certify` and `build` take the request's view. A request with a view waits for the writer's slot, newest view first. Deliveries and pruning keep the lock's arrival order; marshal bounds them.
- The permit moves into the spawned store task, with the guard, and is released when the store work ends, never when the caller drops. It is checked against the finalized view at dispatch.
- A waiter removes its entry when dropped.
- **Rules:** none added beyond AP7, which moves from `App` to the writer. `App`'s three `acquire` calls are deleted. The current view then waits behind at most the one store call already running (a delivery included), whatever is cancelled.

### Owner decision (2026-12-14) and the fixes
The redesign is approved, along with both Medium fixes and the Low. It lands in 6b; #85 stays as reviewed. 6b gets its remaining 2 rounds. If round 2 finds another High in request routing, stop and report whether the scheduling is needed at all.
- **High 1:** the slot is in the store writer. `certify` and `build` carry their view. The permit moves into the spawned store task with the write lock and is freed after the work. The finalized view is rechecked under the lock before spawning. `App`'s three gate calls are deleted.
  - **Tests:** `slot_held_until_detached_work_ends` (a caller aborted mid-work; the slot is held to the end, then goes to view 9 before view 3) and `finalized_view_rechecked_at_start`.
  - Equal views are now served in arrival order.
- **High 2:** a dropped waiter removes its own entry (`Waiting`'s `Drop`), so the map holds live requests only, at most CW's live deferred verifications (O5). Test: `cancelled_waiters_leave_no_entry`.
- **Medium 3:** the pause and the gap are rechecked between ancestry reads, before each store call, and before `propose` and `verify` answer, BV2's window too. Test: `verify_rechecks_before_answering` (a pause during the store wait, and a window that lapses during it).
- **Medium 4:** `Store::holds` is new (memory only). The walk reads only down to the first block whose parent is held, or to just above the committed block, and reads one more after `Missing`. Tests: `holds_committed_and_cached` (execution), and a cached-grandparent case in `ancestry_read_only_as_deep_as_needed` (2 reads, not 3).
- **Low 5:** O5's draft and decision 0042 now give CW's full gate lifecycle (claim and epoch retirement), drop the `min_active` suggestion, and propose `certify_from_embedded_context` as a fallback. The measurement is qualified.
- **Mutations, each caught:**
  - the slot freed by the caller;
  - no recheck at start;
  - waiters keeping their entry;
  - the walk ignoring held ancestors;
  - `verify` answering without the recheck.

## Round 2 (reject; `m1-pr6b-codex-r2.md`, output `m1-pr6b-codex-r2-output.md`)

**Stopped, as the owner directed:** another High in request routing. Nothing is patched. The question for the owner is whether the scheduling is needed at all (analysis below).

| # | Severity | Finding | Verified | Disposition |
| --- | --- | --- | --- | --- |
| 1 | High | An older request can hold the slot while it waits for the lock behind a delivery, so the current view waits behind both. `holds` also queues behind earlier writers on tokio's lock. | Yes (the slot is taken before the lock; deliveries take the lock without it). | For the owner. |
| 2 | High | Kestrel's waiting memory has no fixed bound: one waiter, and possibly an ancestry suffix, for each live CW deferral during a stall. | Yes; it is O5's backlog, which a FIFO lock would hold too. | For the owner (O5). |
| 3 | Medium | Finalization can advance between the recheck and the worker's first poll. | Yes. | Removed if the scheduling is deleted; otherwise recheck in the worker. |
| 4 | Medium | A moving tip can leave the walk fetching toward an obsolete ancestor. | Yes. | Replan on tip movement; applies either way. |
| 5 | Medium | A refusal returns `false` without the answer-time rechecks. | Yes. | Recheck both verdicts; applies either way. |
| 6 | Low | AP3, 0042, O5 and STATUS overstate the FIFO wording and the latency guarantee. | Yes. | Wording, with the decision. |

### Is the scheduling needed? (analysis for the owner)
- **What queues on the store lock.** A deferred verification waits on the store only until it certifies. After that, CW keeps the finished task (O5's memory), but it no longer competes for the store. So verifications queue on the lock only while the store executes more slowly than proposals arrive.
- **The rates.** Each proposal needs at most one block executed: the rest of its path is held, since O2 removed repeated rebuilds. That costs at most 33 ms near the cap (decision 0037, release). Proposals arrive at most one a view, and a block's time is at least 50 ms after its parent's (BV1, BP1). Nullified views take a leader timeout (1 s or more). So the store's load is at most about 0.66 in steady state, and in arrival order the current view waits behind a short queue.
- **Where a queue forms.** Only transiently, behind a long store call. The case is F6's restart rebuild: about 6 s for 181 blocks, measured. For example, 120 verifications at one per 50 ms queue behind that rebuild, then drain at a net 17 a second. That takes about 12 s, during which only the restarted node misses views; the other members carry the chain. It does not sustain itself, because the node does not slow the others, unless more than f members restart while the chain is running. A whole-network restart has no proposals during the rebuild.
- **What the scheduling does not fix.** The memory of CW's live deferrals: the tasks, their blocks, and with FIFO the lock's waiters. That is O5, upstream.
- **Options:**
  - **(a) Delete the scheduling (recommended):** AP7, `gate.rs`, `Stale` and the views on `certify` and `build`, back to 6a's reviewed FIFO writer. Instead, state the throughput premise (execution of one block ≤ the 50 ms block spacing), and have 6e's `m1_stall_recover` measure certification latency during and after the stall, restarted member included. If it ever exceeds the timeout, revisit with that evidence. Findings 4 and 5 are fixed either way. This deletes a rule, and finding 3 with it.
  - **(b) Keep it, but select at writer availability:** one dispatcher picks the newest eligible request when the store is free, deliveries included. That brings back the worker loop 6a deleted (its Highs were the queue's bound and shutdown).

### Owner decision on round 2 (2026-12-14): option (a)
- **Scheduling deleted:** AP7, `gate.rs`, `Stale` and the views on `certify` and `build`. `store.rs` and `store_tests.rs` are 6a's reviewed versions again, plus `holds`.
- **Decision 0042** now records the premise: one maximum-size block executes well under the 50 ms spacing (33 ms measured). 6e's `m1_stall_recover` asserts certification latency under the 1.5 s timeout, the restarted member included. STATUS carries the M2 and M5 measurements and the setup check (warn or refuse above about 25 ms).
- **Finding 3** (finalization racing the worker's start) is gone with the scheduling.
- **Finding 4 (the walk):** it waits on marshal and the tip together (`next_or_moved`). When the committed block moves, or marshal's stream ends and the tip then moves, it plans again from the new committed block. A `Missing` with nothing moved reads one block more.
  - `tip_moves_during_ancestry_fetch` now covers three moves while the fetch is stalled: to the parent (the stalled fetch is never needed), to the candidate itself, and after the stream ended.
  - Without the replan the test fails through the runtime's new one-hour simulated timeout, instead of hanging.
- **Finding 5 (refusals):** `verify` runs the answer-time recheck for either verdict. `verify_rechecks_before_answering` holds a refusal back during a pause. Removing the recheck for false fails it.
- **`leader_proposes_nothing_refused`:** an unreachable parent now leaves `propose` pending (CW cancels it at the leader timeout) instead of returning `None` at once.
- **Finding 6 (the Low):** decision 0042, O5's draft and STATUS are reworded for the premise. AP3 adds `m1_stall_recover` to its proof.

## Round 3, the last (reject; `m1-pr6b-codex-r3.md`, output `m1-pr6b-codex-r3-output.md`)

**Stopped:** the review budget is spent (safety code, 3 rounds). Nothing is patched. The findings go to the owner.

| # | Severity | Finding | Verified | Proposed disposition |
| --- | --- | --- | --- | --- |
| 1 | High | Live application work has no bound during a finality stall. CW's unclaimed deferrals (O5) each keep a walk alive, and a walk whose stream has ended wakes every 50 ms until the committed block moves. | Yes. The memory is O5's; the polling is Kestrel's. | Replace the 50 ms polling with a notification the writer fires after each request: no CPU per waiting walk. The memory stays O5's, upstream. |
| 2 | High | Decision 0042's two-thirds load argument is wrong: the leader's `build` executes the block twice, to fill it and then to certify it (`execution/src/store/build.rs:53-61`, decision 0038 D-3). Deliveries' commits (writes and syncs) are not counted, and verifications can arrive in bursts. | Yes. | Restate the premise as the writer's full service time per view (builds, verifications and commits), and measure it in the sim under load with real commit costs. Or remove the double execution in `build`, which would change decision 0038's D-3. For the owner. |
| 3 | Medium | The walk replans only when the committed height changes; a concurrent certification can cache the missing state at the same height. | Yes. | The same writer notification (finding 1) wakes the walk on any store change. |
| 4 | Medium | The planned `m1_stall_recover` assertion (latency of successful certifications) can miss the failure: Simplex arms its deadline at view entry (`simplex/actors/voter/state.rs:393-405`), and timeouts or cancellations are never measured. | Yes. | Count certifications that miss their view's deadline, and state how long the restarted member may miss views (its rebuild is about 6 s). |
| 5 | Low | Overstated coverage: AP2's negative context cases and AP5's sibling case have no unit test; STATUS lists nine tests instead of ten; AP3's FIFO starts at the lock; O5 conflates live tasks with finished gate entries. | Yes. | Wording, and the tests named. |

Round 3 also confirms that both success paths require store certification, writer work survives caller cancellation, delivery is acknowledged after commit, both verdicts are rechecked, and `holds` is read-only.

### Owner decisions on round 3 (2026-12-14) and the fixes
- **Finding 2, both parts.**
  - **One execution:** `build` hands its fill's executed form to certification (`Store::certify_built`, `Input::Built`), so every other certification check runs and the ledger runs once. Test: `build_executes_once` (one run; held; a second certification is a cache hit; another store certifies the same bytes in one run). Decision 0038's D-3 is amended in place, with a pointer to 0042.
  - **The premise restated and measured:** `sim::measure::writer::writer_work_per_block`. The writer is 38% busy in RAM and 49% on the drive at a 300 ms loaded view, against the 50% target (table in decision 0042).
- **Finding 1:** the walk waits on the writer's change signal (`StoreTask::changes`, a counter bumped after each request), never a timer. `until_unblocked` still checks every 50 ms, but only while the pause or the gap holds.
- **Finding 3:** any store change, a same-height cache fill included, makes the walk plan again. There is a new case in `tip_moves_during_ancestry_fetch`. With the walk never waking on a change, the test fails.
- **Finding 4:** decision 0042, AP3 and 6e's plan step now count certifications that miss their view's deadline (cancellations included). Members that stay up get none; the restarted member only from its restart until 10 s after its first certification.
- **Finding 5:**
  - `verify_verdicts` now covers a context naming the wrong leader, and a round its leader does not lead.
  - `tip_moves_during_ancestry_fetch` covers a sibling commit during a stalled fetch (false: a conflicting branch).
  - STATUS lists the tests correctly.
  - AP3 says the order is the lock's.
  - O5's draft separates the live tasks from finished gate entries.
- **Decided by Claude on the owner's instruction:** the setup check is restated against the new premise (warn above 150 ms, refuse above 300 ms of writer work per view for a maximum block). The owner's earlier 25 ms per-block figure predates the measurement, and this machine takes 112 ms.

## Round 4, the owner's final round (reject; `m1-pr6b-codex-r4.md`, output `m1-pr6b-codex-r4-output.md`)

**Stopped, as the owner directed:** a High. Nothing is patched. It is written up for the morning.

Round 4 confirms the single execution: `Built` shares every check with `Real`, the fill runs the same `new`/`push`/`finish` sequence, and the counter is right.

| # | Severity | Finding | Verified | Note for the owner |
| --- | --- | --- | --- | --- |
| 1 | High | The walks CW keeps alive (O5) now do work driven by the writer. Every finished request wakes every waiting walk, and each one reads the store again (`holds` under the read lock), so the work grows as waiting walks × writer requests, even with no ancestry progress. | Yes (`store.rs`, the change signal; `app.rs`, `certify` and `next_or_changed`). | This is the fourth High tied to O5's backlog (6a round 3; 6b rounds 1, 2 and 4). A Kestrel-side reduction: signal only on changes that matter to a walk (a commit, or a new cached block), and have a waiter replan only when the change touches its path. That cuts the constant, not the product. The bound itself needs CW to stop keeping abandoned deferrals (O5's upstream issue, preserving `certify_from_embedded_context`). Options: (a) file O5 upstream and accept the product until then, with the cheaper signal; (b) a Kestrel patch to the vendored marshal that cancels a deferral Simplex dropped once N newer ones exist; (c) back to the 50 ms poll, which bounds the rate per walk but not the count. |
| 2 | Medium | A ready ancestor can win the race against a store change (`select` polls ancestry first), causing one unneeded read. `has_changed` also counts the walk's own `Missing` request. | Yes. | Recheck after a ready read; skip signalling no-op requests. |
| 3 | Medium | The measurement is a steady-state estimate: five sequential blocks, no bursts or replays. | Yes. | Label it so; 6e validates the premise under load. |
| 4 | Low | Stale text: the `--release` run instruction (the crypto test feature refuses release, so the optimized dev profile is used), the STATUS line still quoting 50 ms, the execution README naming `certify`, and 6e's plan still saying 33 ms. | Yes. | Wording. |

Missing tests it names: eviction during dispatch; a simultaneous ready fetch and store change; a same-height fill after the stream ends (the sibling test opens its feed); the parent-view context case.

**Owner, 2026-12-14 (morning):** option (b), the root-cause fix: consensus Patch 7 in its own PR (#87; decision 0044), with 3 Codex rounds. Then in 6b:
- **Finding 1 (High):** the writer's change signal is deleted (`StoreTask::changes`, the request counter), and the walk polls every 50 ms again. Polling is now bounded, because marshal keeps at most 16 verifications alive. Before each read the walk looks at the store, so a commit or a same-height cache fill ends it early.
- **Finding 2 (Medium):** moot, since the signal is gone. A read already in flight when the parent becomes held costs at most one extra block.
- **Finding 3 (Medium):** decision 0042 labels the measurement a steady-state estimate.
- **Finding 4 (Low):** fixed:
  - the writer measurement's run line (the dev profile at opt-level 3);
  - the execution README's build sentence (`certify_built`);
  - the 6e plan's charge (112 ms and 35 ms);
  - STATUS's O5 line (taken from #87).
- **Missing test added:** a same-height cache fill after marshal's stream has ended (`tip_moves_during_ancestry_fetch`).
- **Also recorded:** the setup check approved (decision 0042, STATUS), and the signature-cost item for PR 10 (STATUS).

One more Codex round (round 5) reviews the result.

## Round 5: approve with fixes (`m1-pr6b-codex-r5.md`, output `m1-pr6b-codex-r5-output.md`)

**Owner, 2026-12-14:** approved. Fix Mediums 1–3 and the Low test-first. Add the two missing tests. Put Medium 4 in the 6e plan. No further round.

| # | Severity | Finding | Verified | Fix |
| --- | --- | --- | --- | --- |
| 1 | Medium | `Store::holds` scans every pending key, so each poll costs more the deeper the stall. | Yes. | `holds(height, digest)` is one lookup on the cache's own (height, digest) key. `holds_committed_and_cached` now checks that a wrong height misses. |
| 2 | Medium | A pause or catch-up gap that begins during a store wait lets the next fetch start. | Yes. `pause_during_store_wait_stops_fetches` failed first: 2 blocks were fetched during the pause. | `next_or_recheck` waits out the pause and the gap before every fetch; the separate wait after each read is removed. |
| 3 | Medium | The measurement's run line does not reproduce decision 0042's stated build, and it hides the table. | Yes. The root `Cargo.toml` keeps dependencies and `kestrel-crypto` at opt-level 2. | Decision 0042 and the module doc now state the build that was measured (workspace crates at opt-level 3, those packages at 2). The run line adds `--no-capture`, and the `#[ignore]` reason is updated. |
| 4 | Medium | 6e's planned 35 ms commit charge cannot be modelled by today's hook. | Yes. The hook charges only executed blocks. | In the 6e plan: 6e charges each successful new commit on its own. |
| 5 | Low | `certify`'s doc still described the deleted signal. | Yes. | Rewritten for the timer and the checks before each fetch. |

**Missing tests added:**
- `store_stop_ends_a_stalled_walk`: no verdict and no polls for 5 s after the store stops.
- `retries_respect_the_timer_after_the_stream_ends`: 18–22 polls a second after marshal's stream ends.

Both pass on the existing code; they pin behaviour that round 5 checked by reading.
