You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff (round 1 of at most 3; safety code: storage and crash recovery).

**What this change is meant to do:** M1 PR 2c1 in `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md` (its PR 2c section and "As built" note). It builds decision 0034 in `kestrel-execution`'s store. Unfinalized blocks live in marshal's cache, so Kestrel writes nothing at certification.
- `Store::certify(block, ancestry)` executes in memory and caches at most 32 executed states, evicting the lowest height first. A parent whose state is missing (evicted, or lost in a restart) is executed again from `ancestry`, matched by parent digest. A branch that does not descend from the committed block is refused.
- Blocks commit only through `Store::deliver` (G5), in height order, with the acknowledgement window of 4. The WAL entry is written and synced at G2 step 1, before the boundary record. `finalize` and its out-of-order buffering are deleted.
- `Store::open` (G4) takes nothing from consensus and replays no speculative block. It checks a WAL entry at h + 1 (it must extend h) and removes it with CW's `Journal::init_at_most` before anything is appended. At most 3 WAL entries are read from h − 1 up.
- The WAL entry's format is unchanged here (2c2 changes it). The configuration ID changes through `MAX_REPLAY_BLOCKS`.

**Review** `git diff origin/main...HEAD`. Read:
- `docs/spec/storage.md`: G1–G5, the Limits rows for executed states and WAL entries read at restart, and Failure handling;
- `docs/decisions/0034-unfinalized-blocks-in-marshal.md`;
- `docs/spec/execution.md`: AP2, AP3 and AP5;
- the plan's Global Constraints, Review Focus 4–5 and PR 2c section.

## Check

1. **Correctness against the spec.**
   - G1: nothing durable at certification.
     - The cache bound and eviction order.
     - The ancestry walk: matching, `ForeignBranch` versus `MissingAncestry`, `Height`.
     - Every ancestor's roots checked.
     - Every layer held until the block's roots are computed.
     - A committed block certifying again.
   - G2: the WAL write before the boundary record; the crash points.
   - G4: steps 1–7 as written, especially step 5's check and removal, and the bound of 3.
   - G5: the window [h − 4, h] answered from the archive; corruption below it or for a sibling; a gap refused; a cached or re-executed block at h + 1.
   - Is anything accepted that should be refused, or refused that the spec allows?
2. **Crash safety.**
   - Does every crash point still restart to a consistent tip with no finalized block lost?
   - Is `init_at_most`'s removal durable, and safe to repeat if a crash interrupts it? Check the pinned CW source (`storage/src/journal/segmented/variable.rs`, `manager.rs`).
   - Can a WAL section ever hold two entries?
3. **Safety rules.** Any panic, unchecked arithmetic or unbounded allocation reachable from a block, the ancestry or the disk? Is corruption ever treated as missing data, or the reverse?
4. **Tests.** Does each named test prove its rule? Is any case missing from Review Focus 4–5 or G4 step 5?
5. **Simplicity.** Is anything more complex than it needs to be, or left over from the deleted design?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
