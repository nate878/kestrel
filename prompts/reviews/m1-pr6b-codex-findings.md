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
