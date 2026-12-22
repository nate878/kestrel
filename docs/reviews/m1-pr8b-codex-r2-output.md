**Verdict: reject.** D-9 is partly closed. The watchdog covers every network wait, but valid replies can leave the old deadline running. This is a second High in the retry area, so `CLAUDE.md` calls for stopping and reporting to the owner. Test execution is **unverified**.

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `begin.rs:100,145,160,201,237` | D-9 partly closed. Valid replies can arrive before expiry and still time out. | The watchdog covers offer, state, backfill and pins. State acceptance refreshes it. An offer refreshes it only after state sync, backfill only after the archive write, and pins never refresh it. A valid offer arriving at 9:59 can leave state fetching one second. | Refresh at validation, before subsequent I/O. Keep the resolver verdict separate where needed. |
| Medium | `begin.rs:114` | Wall-clock rollback extends the retry window. | Pinned CW `tokio/runtime.rs:706–712` uses `SystemTime::now()` for `current()`. The watchdog recalculates after each sleep, so a backward adjustment extends the wait. | Reset a CW duration timer on validated progress. |
| Medium | `state/sync.rs:345` | Engine classification partly closed. | `InvalidState` and rebuilt ops-root mismatch are local. `InvalidTarget` describes the offered range. CW `engine.rs:340–358,604` can emit `InvalidResponse` only when its verification disagrees with the window on this path. The current mapping can blame the offerer for that disagreement. | Classify `InvalidResponse` as local here. |
| Low | `sync/source.rs:79–95` | D-1’s last-valid-reply metric omits non-state replies. | `touch` changes the watchdog timestamp only. | Update the gauge on every validated reply. |

**Other round-one findings**

- **Window closed.** `window.rs:110–130,183–205,251–264` matches CW `engine.rs:67–102` and records the verified replacement’s actual length before returning `(response, None)`. CW schedules nonoverlapping gaps and applies the contiguous run after each result. The window and outstanding batches preserve both caps for any accepted replacement length.
- **D-8 closed.** `state/sync.rs:253–256,279–302` binds `e` to the authenticated ops root before cross-peer fetches. An honest responder serving that size cannot inherit the offer’s size fault. `Tip` encodes and decodes `last` symmetrically within `VALUE_MAX` using CW’s one-operation response bound. `serve.rs:222–236` holds the store read lock through proof construction.
- **Unmarked data closed.** `begin.rs:90–97` runs the same staging and leftover classification as `Handover::begin` before fetching. The `may_begin` “read-only” comment should acknowledge Q1’s metadata repair writes.

**Missing tests**

- `window_records_only_verified_candidates` checks one shorter replacement. Combine replacements with a delayed boundary through QMDB and assert both caps and completion.
- `sync_rejects_last_commit` checks forged size and zero source calls in-process. Add a wire test that observes both peer verdicts.
- `engine_invariant_failures_are_local` checks enum mapping. Add an engine-path test for local failure without a peer penalty.
- `unmarked_data_refused_before_any_peer` checks preflight only. Run `join` after deleting both ID blobs from a completed store and assert zero requests.
- `sync_start_without_answers_stops` covers offer silence only. Test silence and near-deadline valid replies in every phase.