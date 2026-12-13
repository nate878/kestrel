You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of at most 3 (safety code: storage and crash recovery).

**What this change is meant to do:** M1 PR 2c1 builds decision 0034 in `kestrel-execution`'s store. Round 1 rejected it. Your findings and the responses are in `prompts/reviews/m1-pr2c1-codex-findings.md`. The fixes are in commit `3bfce22`:
- the executed-state cache evicts only leaves;
- a cached state is used at delivery only for an identical block, and commit writes that block;
- a finalized block that fails G1 is corruption;
- R3 keeps G5's acknowledgement window (an owner decision);
- the WAL replay counts every entry, keeps one slot per height, and halts on two entries at one height.

Medium 6 (rebuild depth) is answered from decision 0034 §4 and goes to the owner before 2d. Do not raise it again unless the fixes make it worse.

**Review** `git diff 8178945..HEAD` first, then `git diff origin/main...HEAD` for anything the fixes broke. Read:
- the findings file;
- `docs/spec/storage.md`: G1–G5, R3, and the Limits rows for executed states and WAL entries;
- `docs/decisions/0034-unfinalized-blocks-in-marshal.md`.

## Check

1. Does each response fix its finding? Is the stated evidence right, and does each named test fail without its fix?
2. **Leaf eviction.**
   - Can the cache still hold a block whose parent is neither cached nor committed, after any sequence of certify, deliver, `drop_stale` and eviction?
   - Can eviction loop, or leave more than 32 states?
3. **Delivery.**
   - Is the equality check sufficient: header, changes and receipts?
   - Does commit write exactly the executed block to the WAL and the archive?
   - Are the failing-finalized and gap paths classified as the spec says?
4. **R3 and the window.**
   - Does b ≤ tip − 4 keep every block G5 can be asked to answer?
   - Does it break Y2, Y5, G4 step 3's floor check, or the `SPAN_MAX` arithmetic near genesis and at `u64::MAX`?
5. **WAL replay.**
   - Is the count of 3 reachable in every legitimate crash state, including a stop after publication before the WAL prune, during handover (kind 1) and at genesis?
   - Is any legitimate state now refused?
6. Any new High, panic, unchecked arithmetic or unbounded allocation reachable from a block, the ancestry or the disk.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 700 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
