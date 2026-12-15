**Reject.** D-9 still permits the 10-minute deadline to reset without real progress. This is round 3 of 3.

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `sync/begin.rs:154` | A refused first offer resets the deadline. | `checked_tip` binds the certificate to the header. Y1’s root, witness, range and D-8 proof checks run later in `state/sync.rs:254–255`. An offer that fails those checks just before expiry buys another 10 minutes and consumes the first-offer signal. | Signal after all offer checks pass, before replay. |
| Medium | `sync/source.rs:109–135` | State feedback counts operations Commonware already holds. | CW skips held ranges for ordinary requests, but separately requests a boundary on a partial pruned resume and discards its already-held operation (`qmdb/sync/engine.rs:370–400, 512–520`). The relay counts it as new. Retry attempts also lose the window’s bookkeeping. An indefinitely repeatable peer-only loop is **unverified**. | Track new coverage across attempts, using the resumed journal bounds. Count newly acquired boundary pins separately from operations. |
| Medium | `sync/begin.rs:244–251` | Pins signal too late to extend the deadline. | History validates the pins before the leaf, sizes, WAL, boundary, ID and G4 open. The signal fires only when `join` can already return success. | Signal when the history root check passes. |
| Low | `sync/progress.rs:75–85` | The bytes metric omits offers and pins. | Both advance the gauge with zero bytes. | Pass the accepted reply lengths. |

Backfill signals after the archive sync, consistent with the refined **newly written** criterion. `stalled` reads no clock and uses CW’s Tokio sleep. `InvalidResponse` maps to a local error, consistent with the window and CW running the same proof check. The two moved tests preserve main’s assertions and adapt the offer call to its new API.

**Missing tests**

- `repeated_offers_and_pins_do_not_reset_the_deadline` checks the guards together. Test each first signal independently and exercise refused-then-valid offers through `join`.
- `real_progress_resets_the_deadline` checks synthetic state/block signals. Exercise resumed state, durable backfill and validated pins through the actual handover.
- `engine_invariant_failures_are_local` covers every pinned enum variant. Exercise propagation to `Stop::Store` and verify no peer is blocked.

Test execution is **unverified** in the read-only workspace.