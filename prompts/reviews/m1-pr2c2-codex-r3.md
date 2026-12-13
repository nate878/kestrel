You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 3 of 3, the last (safety code: a storage format).

**The change** (M1 PR 2c2, decision 0036): the WAL entry becomes `(kind, header, changes, receipts, finalization)`. Kind 1, X's synced boundary entry, carries X's finalization, which must name X. Your round-1 and round-2 reviews and the responses are in `prompts/reviews/m1-pr2c2-codex-findings.md`.

**Review** the round-2 fix in `git diff ffcf8fb..HEAD`, then `git diff m1/pr2c-rebuild-depth...HEAD` as a whole for anything earlier rounds missed. The base branch is reviewed separately; ignore its changes.

## Check

1. **Round 2's fix.** `Wal::init` (`crates/execution/src/store/disk.rs`) refuses a synced entry that is not the WAL's first frame.
   - Can any state the writers produce (the handover, Y5; commits, G2, including step 5's pruning; a restart's removal of entries above the boundary) put a synced entry after another frame? A false corruption would stop an honest node.
   - Is the frame count the right measure of "oldest" when CW replays sections in order?
2. **Restart and AP6 as a whole.** With at most one synced entry and it the oldest, is `synced_finalization` right in every WAL state the writers produce?
3. **Anything new** in the whole diff, against the execution spec's "WAL entry" section, storage G2 step 1, Y5 step 4 and decision 0036.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
