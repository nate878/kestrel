# M1 PR 8b: Codex findings

## Round 1 (`m1-pr8b-codex-r1.md`; output `m1-pr8b-codex-r1-output.md`): reject, 3 High, 2 Medium. Stopped for the owner

Each finding was checked against the code and the pinned CW source.

- **High 1, confirmed: replacement candidates bypass the fetch window.**
  - CW's sync engine takes each replacement straight from `Feedback::reject` (`qmdb/sync/engine.rs:336-358`).
  - So the window's kind and length checks, and its prefix record, see only the first candidate. A replacement of a different length leaves the recorded prefix wrong, and the `BUFFERED_*` caps no longer hold.
  - Fix inside the design: the window wraps the feedback. Each replacement is checked and recorded, and progress is recorded only on an accepted candidate. This adds a relay task in the window (a `Spawner` context again). No owner decision is needed.
- **High 2, confirmed: a bad offer can get honest responders blocked.**
  - The witness authenticates o, but not e.
  - Since D-1, the offer and the responses come from different peers. If an offer names another retained size e′, every honest proof at e′ fails against o, and the responder is refused (`Invalid`, blocked).
  - This needs a wire-format decision. Options are in STATUS.
- **High 3, confirmed: retries per sync have no bound.**
  - CW's resolver re-queues a timed-out or empty key forever, with a saturating counter and a 250 ms delay (`p2p/fetcher.rs:530-535`, `p2p/engine.rs:216-218, 558-570`).
  - D-1 deleted Kestrel's per-peer retries and peer limit. Codex reads this as breaking the hard rule that network input never causes unbounded retries.
  - This needs an owner ruling.
- **Medium, confirmed: a complete store with both ID copies lost waits for an offer.**
  - `Store::open` gives `ConfigIdMissing`. `Handover::begin`'s `NotFresh` check runs only after an offer arrives.
  - Fix: classify the directory (staging marker, data) before fetching.
- **Medium, confirmed: some local CW engine failures are treated as the offer's fault.** Examples: `InvalidState` and an ops-root mismatch of the rebuilt database (CW `engine.rs:559-569, 735-759`).
  - Fix: stop locally on engine invariant failures, and attribute only the failures of checks on peer data.
- **Missing tests (noted):**
  - replacements of different lengths under the caps;
  - real QMDB through `StateSource`;
  - a valid certificate naming another header;
  - lost ID;
  - retry exhaustion.

### Owner's ruling (2026-12-15) and the fixes

- **High 2: option A (D-8).** `Offer.last` carries the operation at e − 1 proved at e leaves; it is in `Tip` on the wire and checked before any request. The last-commit fetch and its feedback loop are deleted.
- **High 3: option A, kept minimal (D-9).** `SYNC_STALL`: a syncing start with no valid reply for 10 minutes stops with `Stop::Sync`. There are no per-request counters.
- **High 1:** the window checks every candidate's proof as CW's engine does. Only the accepted candidate is recorded, and it goes to the engine without feedback.
- **Mediums:**
  - `Handover::may_begin` refuses unmarked data before any peer is asked.
  - CW engine invariant failures are local (`engine_failure`).
- **Rules:**
  - Added: the offer's own proof (D-8), the deadline (D-9), and the window's proof check (CW's own check, run earlier).
  - Removed: the last-commit fetch, `Reject::Engine`, and two test-only faults.

## Round 2 (`m1-pr8b-codex-r2.md`; output `m1-pr8b-codex-r2-output.md`): reject, 1 High, 2 Medium, 1 Low. Stopped (process rule 3)

- **Closed, per Codex:**
  - the window (replacements are checked and recorded at their real length; the caps hold);
  - D-8 (e is authenticated before any cross-peer request; the `Tip` codec is within `VALUE_MAX`);
  - unmarked data (`may_begin`).
- **High, confirmed: D-9 is partly closed.** Valid replies do not all reset the deadline when they are validated.
  - An offer resets it only after its state sync (`begin.rs:162`).
  - A backfill reply resets it only after the archive write (`begin.rs:204`).
  - Pins never reset it.
  - This is the second High in a row in the retry bound's area, so process rule 3 applies: stop and report.
- **Medium, confirmed: the deadline uses wall-clock time.** CW's tokio `current()` is `SystemTime::now()` (`tokio/runtime.rs:706-708`), so moving the clock back extends the wait. CW's `sleep` is monotonic.
- **Medium: `InvalidResponse` should be local.** The window now runs CW's own check first, so the engine refusing a response means the two checks disagree locally.
- **Low:** D-1's "last valid reply" gauge counts only state replies.

### The simpler design proposed to the owner

One progress signal, sent at each point where a reply is validated:
- the offer, when `checked_tip` passes;
- a state candidate, when the window accepts it;
- blocks, when Y3's checks pass, before the write;
- pins, when they are accepted.

The watchdog races CW's monotonic `sleep(SYNC_STALL)` against that signal and never reads the clock. Each signal restarts the sleep, and the gauge is set on the same signal. This removes `Progress::progressed`, `touch(now)` and the wall-clock arithmetic, and adds one `watch` channel. `InvalidResponse` becomes local.

### Owner's ruling on round 2 (2026-12-15) and the fixes

- **Approved:** the deadline redesign, with one rule. Only real progress resets the deadline: newly accepted state operations, a newly written block batch, and the offer or pins accepted the first time.
  - `sync::progress::Progress` sends one signal.
  - `begin::stalled` races CW's monotonic sleep (`tokio/runtime.rs:711-713`) against it and never reads the clock.
  - Tests: `repeated_offers_and_pins_do_not_reset_the_deadline` (fails if a repeated offer counts) and `real_progress_resets_the_deadline`.
- **Low:** the metrics count every kind of progress. `blocks` is new, and `bytes` covers every progress reply.
- **Medium:** `InvalidResponse` is local.
- **Rules:** added: first-time-only for the offer and pins. Removed: the wall-clock deadline, `touch` and `progressed`.
- **#104** was merged with `main` after #103 merged. Two moved tests took main's newer version.

## Round 3, the last (`m1-pr8b-codex-r3.md`; output `m1-pr8b-codex-r3-output.md`): reject, 1 High, 2 Medium, 1 Low. Stopped: round budget used; third round in a row with a High on the deadline

- **Closed, per Codex:**
  - `stalled` reads no clock and uses CW's tokio sleep;
  - `InvalidResponse` is local;
  - backfill signals after its batch is durable;
  - the merge kept main's tests.
- **High, confirmed:** a first offer signals at `checked_tip` (`begin.rs:154`), before Y1's root, witness, range and D-8 checks (`state/sync.rs:254-255`).
  - An offer that fails those checks still restarts the deadline, and uses up the first-offer signal.
  - Not fixed. Proposed: expose Y1's offer checks (`check_offer`, `last_commit`) and run them in `join` before signalling.
- **Medium:** state progress can count operations CW already holds. On a pruned partial resume, CW asks for the boundary again and discards the operation it already holds (`qmdb/sync/engine.rs:370-400, 512-520`).
  - Codex marks a repeatable peer-only loop as unverified.
  - Not fixed. Proposed: count state progress against the engine's journal bounds, or count only operations past the highest seen.
- **Medium:** pins signal only once `finish` has succeeded, though the history check passed long before.
  - Not fixed. Proposed: signal when the history sync accepts them, inside `finish`.
- **Low:** the bytes metric leaves out offers and pins.

### Owner's ruling on round 3 (2026-12-15): rule 3 applies; the simpler design (D-10)

- The progress deadline is replaced by one total limit per syncing start: `SYNC_LIMIT`, 30 minutes, raced against CW's monotonic sleep.
  - On expiry the start stops with `Stop::Sync`; a restart resumes from what is stored.
  - The progress signal and its reset rules are deleted.
  - Tests:
    - `sync_start_without_answers_stops` stops at 30 minutes. It fails with the limit removed.
    - `progress_metrics_count_every_kind` checks the Low: bytes now cover offers and pins.
    - Resuming after the limit runs in 8c's sim (`m1_state_sync`), where a chain is finalized.
- Round 3's High and both Mediums concerned the progress signal, which is gone, so they are moot. The Low is fixed.
- **Rules:**
  - Removed: the progress deadline, its signal, and the first-time-only rule for offers and pins.
  - Added: one 30-minute limit.
- 8b's three rounds are used, so a narrow Codex check covers only the deletion and the limit (`m1-pr8b-codex-fixcheck.md`).
- **Narrow check (`m1-pr8b-codex-fixcheck-output.md`):** the deletion and the test are verified; the limit was partly verified.
  - Gap: `Store::open` and `may_begin` ran before the timer. Fixed: the limit now starts at `join`'s entry and races the whole body (`opened_or_synced`).
  - Relay tasks and in-flight storage flushes can briefly outlive the drop. Relays exit once their feedback closes. Neither is the peer's work.
