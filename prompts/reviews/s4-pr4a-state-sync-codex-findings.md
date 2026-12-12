# Codex findings: S4 PR 4a, state sync (#40)

## Round 1

Reviewer: Codex CLI, read-only, on `s4/sync` at `35020de`. Prompt: `s4-pr4a-state-sync-codex.md`. The review, verbatim:

> **Verdict: request changes.** A delayed boundary response can defeat the fetch window on a fresh pruned sync. The offer checks bind replay to the finalized header, and the configuration ID is written after the rebuilt canonical root matches. Tests are **unverified** because the read-only sandbox precluded running Cargo.
>
> | Severity | File or rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | High | `window.rs:139–163`, Y1.3 | A pending boundary can let the buffer exceed both caps. | On a fresh pruned sync, CW requests the boundary operation at `s` and starts ordinary requests at `s + 1`. The window advances its prefix from `s + 1` as replies arrive, while CW’s journal stays at `s` until the boundary arrives. `peak()` excludes that growing run. | Hold ordinary requests until the boundary response completes, then seed the window from the lowest operations request. Correct Y1.3 to cover the boundary. |
> | Medium | `sync.rs:40–41`, `window.rs:168–173` | Response limits use the wrong operation and proof bounds. | Ordered updates encode a second 32-byte key. The CW size helper budgets proof digests per operation, while the Limits row references B1’s 122-digest bound. The byte-only check also lets over-long batches reach `record()` before CW rejects them. | Derive `OP_MAX` from the codec and check proof size, response shape, and the requested operation count before recording. |
> | Medium | `sync.rs:251–257,273` | Local storage failures are reported as peer rejections or discarded. | `sync::Error::Database` falls through to `Reject::Engine`, including local corruption reported during journal recovery. A failed `destroy()` is ignored. | Propagate local storage errors through `SyncError::State` and preserve cleanup errors. |
> | Medium | `sync.rs:123–131,232–246`, Y1.5 | Changing peer ranges can discard verified progress. | Each peer supplies its own valid `s`. CW’s `init_sync` clears a journal that cannot cover the new start, before that peer proves it can serve replay. | Keep a fixed range for each resumable attempt, or specify which range changes permit a reset. |
> | Low | `sync_tests.rs:175–193` | The greedy test does not assert that the window held a request. | The fixture delays the lowest pending operations request and serves short batches ahead. `ops > 0` proves only that some data arrived out of order. `STATUS.md` reports an over-cap run with the window disabled, which is unverified here. | Assert that a request was held, or add a control with the gate disabled. |
>
> **Missing tests**
>
> - Fresh pruned sync with a delayed boundary and fast valid batches, measuring occupancy from CW’s journal tip.
> - Resumed sync with higher first requests polled before the lowest, plus short and over-long responses.
> - A peer fails after durable progress, then a second peer resumes. Cover both matching and changed starts.
> - Local corruption and failed cleanup propagate as state errors. An interrupted install cannot pass ordinary open before the ID is written.

### Responses

Each finding was checked against CW v2026.11.0 and fixed test-first. Red is `2eccb04`; the spec corrections are `1b84068`, pending owner approval with the rest of Y1.

- **High, boundary defeats the window: confirmed, fixed.**
  - **Cause:** CW asks for the boundary at s first, then for operations from s + 1 (`engine.rs:370-417`). The journal cannot move until it has the operation at s. The window measured its prefix from s + 1, so it neither held requests nor counted that run.
  - **Measured:** a peer holding back the boundary and answering everything else at once with 8-operation batches held 35,276 operations fetched but not applicable. The peer itself measured this (`Faulty::peak`), against a cap of 12,288.
  - **Fix:** while the boundary request is outstanding, the prefix is s. A resumed sync also asks for the boundary again (`engine.rs:577-579`), so its first requests past s + 8,192 wait for that one answer. The boundary is never held, so this cannot deadlock.
  - **Tests:** `sync_fetch_window_bounded` now measures at the peer and covers both the tip and the boundary attack. It also asserts that the peer filled at least half the window.
- **Medium, response limits: fixed.**
  - **`OP_MAX`:** it now counts the update's next key (1 + 32 + 5 + 4,096 + 32 = 4,166). `op_max_bounds_every_operation` encodes the largest update (4,163 bytes, over the old 4,143) and the largest commit.
  - **Over-long and wrong-kind responses:** the window refuses them before recording, as `more operations than asked` and `the wrong kind of response`; both cases were added to `faulty_peers_dropped_and_next_tried`. The leaf count and the proof stay CW's checks. A well-shaped but invalid batch can move the prefix until CW refuses it in the same poll, which ends the attempt, so any excess lasts only for that poll.
  - **Proof bound:** the Limits row now names the bound the code uses and CW's decoder enforces: `max_response_size` with 122 digests per operation. B1 bounds the wallet's frames, not range proofs.
- **Medium, local errors reported as peer rejections: fixed.**
  - `sync::Error::Database` becomes `SyncError::State`. Everything CW stores was first verified against o, and o against the header, so a database error is the node's.
  - A failed `destroy()` is also a state error.
  - The tests inject storage faults through the deterministic runtime's `storage_fault_config`: `local_storage_error_stops_sync`, and a failed removal in `sync_rejects_rebuilt_root_mismatch`.
- **Medium, changing ranges discard progress: the spec claim was wrong, and now the spec matches CW.**
  - CW's sync journal "may reuse or discard" data inside a new range (`journal.rs:21-33`). Y1.5 now says that a next peer with the same s reuses verified operations, and that with another s CW may fetch them again, at most once per peer tried (8).
  - Pinning one s for the whole sync would let a first peer with an unusual s get every honest peer rejected, so the code keeps per-peer ranges.
  - `next_peer_resumes_verified_progress` covers both cases.
- **Low, the greedy test did not prove the window held anything: fixed.** The measurement is now independent of the window. The test asserts that the peer filled at least half the window. Each mutation run removes one guard and checks that a test then fails; this time they covered the boundary rule, clearing it, the count check, the kind check, the database mapping, the cleanup error and `OP_MAX`.
- **Missing tests:**
  - Interrupted install: `sync_resumes_after_interruption` now asserts that the half-synced directory refuses `State::open` with `ConfigIdMissing`.
  - Requests polled out of order: the first requests of a resumed sync all lie within 4 × 1,024 operations of each other, well inside the window, so none is held whichever is polled first. The resume test exercises this.

## Round 2

Reviewer: Codex CLI, read-only, on `s4/sync` at `1a90f94` (prompt: the round-1 diff, the spec corrections and this file). The review, verbatim:

> **Verdict: approve with fixes.** The boundary gate cannot deadlock the pinned engine on a fresh or resumed sync. The boundary request at `s` always fits through the gate, and its reply or retry exhaustion releases the wait or ends the attempt. After a valid reply, the lowest operations request can proceed. I found no new peer-triggered panic or unbounded wait.
>
> For a valid finalized target and its resumed journal, I found no peer-input path to `sync::Error::Database`. CW verifies operations and boundary pins before use, and rejects bad replies through its engine or source errors. The local-error and failed-cleanup mappings, `OP_MAX`, and early response-kind and count checks resolve their round‑1 findings. This was a static review. I did not run Cargo tests in the read-only sandbox.
>
> | Severity | File or spec rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | Medium | `sync_fixtures.rs:142–162`, `sync_tests.rs:195–198` | `Faulty::peak` measures replies beyond the first gap, rather than peak fetched-but-unapplied occupancy. | It excludes the gap-closing reply and the run that becomes contiguous as soon as that reply arrives, before CW appends them. It also counts the last-commit preflight reply, which never enters replay. Filling half the window does not establish that the gate held a request. | Measure CW’s buffer after receipt and before application, exclude preflight, and assert that the gate held a request or retain a gate-disabled control. |
> | Low | Y1.3 | The boundary explanation overstates CW’s resume behavior. | A partial journal can apply from its existing tip while pins are pending. CW also skips the boundary request at `s = 0` or when it recovers local pins. | Limit the application claim to fresh pruned sync and describe the clamp as applying whenever a boundary fetch is pending. |
> | Low | Y1.4–Y1.5 and failure table | The progress-retention and retry claims are too broad. | CW keeps out-of-order verified replies in memory until the gap closes. Install mismatch destroys the rebuilt database, and failed destruction stops the sync. | Describe reuse of the recovered journal prefix. Make the mismatch retry conditional on successful cleanup. |

### Responses

- **Medium, `Faulty::peak` measures the wrong thing: fixed.**
  - **New bound:** the peer now computes an upper bound on CW's buffer when each reply is returned. It counts the operations past the contiguous run of the earlier replies CW has handled, plus the latest four replies whole. CW has at most four requests out, handles replies in arrival order and applies everything contiguous on each (`engine.rs:512-557`), so at most four replies are unhandled. The last-commit check is no longer counted.
  - **Control:** CW's sync is run straight from the same greedy peer without the window, using the config now shared through `sync::sync_config`.
  - **Measured:**

    | Peer | With the window | Without the window | Cap |
    | --- | --- | --- | --- |
    | Holds back the tip request | 8,224 | 35,275 | 12,288 |
    | Holds back the boundary | 8,217 | 35,275 | 12,288 |

  - The test asserts both sides, so it shows that the window held requests back.
- **Low, Y1.3 overstated resume: fixed.** Only a fresh sync applies nothing before the boundary arrives. A resumed sync is held back only until that one answer. CW asks for the boundary whenever s > 0 and the pins are not held.
- **Low, Y1.4 and Y1.5 too broad: fixed.** Only the journal's contiguous run is reused, and verified replies past it are lost with the attempt. A failed discard after a root mismatch is a local storage error, and the failure-table row says so.
- **Database errors:** round 2 found no path from peer input to `sync::Error::Database`. The mapping to `SyncError::State` stands.

