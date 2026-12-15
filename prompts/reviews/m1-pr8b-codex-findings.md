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
