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
