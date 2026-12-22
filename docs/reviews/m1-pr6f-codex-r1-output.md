**Verdict: Approve with fixes.** No High found. PR #96’s body and fresh test runs are unverified. I reviewed the diff, pinned source, and controls recorded in Git and `docs/STATUS.md`.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `m1_restart_after_repaired_commit.rs:96` | The fixture deletes already-durable certificates. | CW `actor.rs:2024–2044` waits for both archives before dispatch. A torn sync can leave blocks alone, and a subsequent reopen can dispatch them. This rollback retains later commits, processed height, and round cutoff from acknowledgements that could see the now-deleted certificates. | Interrupt one archive sync before dispatch, then reopen and observe the repair and AP6’s selected starts. |
| Medium | `m1_finalize_after_execution.rs:55,94` / AP1–AP2 | Certification-report timing is a proxy for durability and does not prove execution. | CW can persist via `verified_deferred` before reporting certification. A pre-hold durable block can report and vote during the hold. The existing B3 probe checks synced bytes at release. | Use B3 for durability and correlate execution and parked writes with the candidate on both certification paths. |
| Medium | `ns.rs:258` | The hold misses synchronous writes. | The prunable archive’s deferred index/value handles reach wrapped `start_sync`, but CW metadata’s blocking flush can use `write_at(SYNC)` directly. Later archive operations can also wait on a parked handle and stall the actor. | Gate `SYNC` writes too, or narrow the hold to the block-cache barrier and document its scope. |
| Medium | `m1_catch_up.rs:110,246` | The V2 check can miss the 12,000-header limit. The BV2 checks can match different blocks. | Timestamp search is correct under BV1. A spacing gap can move the edge inward. The two `.any()` calls accept different digests. The member-stop poll catches the short-index control if it stops a member during buildup. | Require ages 599,950/600,000 ms and match certification, finalization, and commit on one day-old peer block. |
| Medium | `m1_committee_clock_jump.rs:112` / `ns.rs:303` | AP4 masks BV2, and outstanding deadlines keep their old translation. | The 60 s pause outlasts a 60 s setback’s BV2 wait. `sleep_until` samples skew once. | Exercise BV2 separately and test a deadline across a step. |
| Medium | `m1_restart_with_empty_cache.rs:131` / `m1_transfers_finalize.rs:89` | Aggregate observations can hide rule failures. | Work size does not identify the AP5 gap at verification. Nonce polling can skip intermediate commits. | Capture gap at verification and check BP2 via ordered receipts at one height. |

With zero skew and inactive holds, I found no simulated I/O or timing change. Fixed-seed replay and CI resource headroom are unverified.

**Missing tests**

- G4 kill/restart: assert the documented post-restart commit and check released votes against the synced journal. D4 checks conflicts.
- Withheld finality: assert certification advances during the stall and member 6’s vote contributes to the first resumed finalization.