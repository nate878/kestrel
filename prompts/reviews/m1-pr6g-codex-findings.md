# M1 PR 6g: Codex findings

## Round 1 (approve with fixes; `m1-pr6g-codex-r1.md`, output `m1-pr6g-codex-r1-output.md`)

Reviewed at `0525184`. Reviewer: Codex CLI 0.172.0 (`codex exec -s read-only`, run locally; tests not run). No High.

| # | Severity | Finding | Verified | Disposition |
| --- | --- | --- | --- | --- |
| 1 | Medium | `start_only` runs neither replay nor CW's floor filter, so Task 9's "replayed below the floor" is not exercised. `binding_written_after_first_vote`'s crash case checked BINDING only after another vote, which K3 itself could have written. | Partly. The second half is right: with K1 step 6 disabled, that case passed (the replay report raised the cell). On the first half: CW's voter drops every replayed artifact at or below its floor before reporting it (`simplex/actors/voter/actor.rs:1166-1168`). So a replay with all own votes below the floor raises nothing, and for the record it is the same as no replay. Step 6 is the only writer in both cases. Setting it up for real needs a voter that lags its own marshal (nullifying views behind the finalizations marshal backfills), a network setup for one property that `start_only` already covers. | **Fixed:** the crash case now halts the member after step 6's second sync at start, before its engine runs, and checks that it sent no vote and BINDING is voted. Then it restarts and votes. **Answered** with this evidence: the docs of `journaled_vote_then_lost_journal_retires` now give the equivalence. |
| 2 | Medium | P1: K1 can hide a wrong recovered record (it re-runs step 6 or K5); no tear keeps K5's shrinking resize; K6 started the peers between the halt and the cut. | Yes. | **Fixed:** each case now reads the cut record before K1, from a scratch copy, so CW's repair on open does not touch the victim's image. It must be the record before the write (sync 1 not landed) or after it, exactly: KEY held and BINDING. K5 adds a tear per sync with the resize landed and the write torn. The cut now comes right at the halt in every case, K6 included. |
| 3 | Low | The hook counts storage barriers; CW's `normalize` adds one when it repairs a copy. | Yes. | **Fixed (docs):** `crash.rs` states the counting scope, and that every armed fixture starts from two valid copies. |
| 4 | Low | Provisioning checks the generated public key; the persisted key is inferred, and a concurrent draw could take the queued bytes. | Yes, as stated. Each start checks the key K1 returns: the engine refuses a key outside the genesis committee (`engine.rs`, "this node's vote key is not in the genesis committee"), and every coded run starts every member. Provisioning runs with the member down, and it asserts that the queue is empty afterwards. | Answered with this evidence; no change. |

**Found while fixing finding 1:** the changed crash case failed M3 once, with "the ancestry of the block finalized at view 48 reaches an unknown block". That was a race in `Coded::finish`, not a fork. M3 walks the parents the probe records at marshal's delivery, and Simplex can report the run's newest finalization a few ms before any member's marshal delivers it. `finish` now waits (`Coded::settle`, at most 5 s) for a moment when every finalized block has been delivered somewhere. A block still undelivered after 5 s fails M3 as before. With the wait, the case passes.

Missing tests named by Codex:
- A below-floor engine replay followed by a journal loss: answered in finding 1.
- Interrupted K1 syncs checked against the durable journal entries: `k1_step6_interrupted_at_each_sync` relies on the run's D4 check over every released vote, which includes the replayed journal's.
- A pre-K1 record-state comparison for every P1 cut, including a retained shrink: added (finding 2).
- A failing retention prune resolving `Running::stopped()`: decision 0051, D-3. A prune writes storage only past 2^18 committed heights; the shared store-request path is tested.

Round budget: safety code, up to 3 rounds if a High appears. This round had no High. Findings 1 and 2 change tests, not behaviour, so no round 2 is run.
