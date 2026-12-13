You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 3 of 3, the last (safety code: storage and crash recovery).

**What this change is meant to do:** M1 PR 2c1 builds decision 0034 in `kestrel-execution`'s store. Round 2 rejected it on a High: certification answered on a cached header digest without checking the payload. Under process rule 3 the owner chose design (A). The rounds and responses are in `prompts/reviews/m1-pr2c1-codex-findings.md`. Commit `ed1593a` applies (A) and round 2's other fixes:
- `block::admit` runs before any lookup, in `certify`, in `deliver` and for each ancestry block. It reads the header, bounds the block, and requires `tx_root` = `body_root(changes, receipts)` (the test path's stand-in until 2d's BV1). After it, the digest is the only identity.
- `deliver`'s payload comparison and `Pending`'s block copy are removed.
- `Wal::init` decodes headers at their section's height.
- Eviction tracks leaves.
- `Handover::begin` keeps G5's window.

Owner decisions not to reopen:
- (A) itself;
- decision 0034's unbounded rebuild depth (measured in a later PR);
- R3 keeping the window.

**Review** `git diff 3bfce22..HEAD` first, then `git diff origin/main...HEAD` for anything the fixes broke. Read:
- the findings file;
- `docs/spec/storage.md`: G1, G4, G5, R3, Y2 and the Limits rows;
- `docs/decisions/0034-unfinalized-blocks-in-marshal.md`.

## Check

1. **Does (A) close the High everywhere?** Is there any path where a digest lookup answers for a block whose body was not checked against its header? Check:
   - `certify`: the cache hit, the committed path and the walk's cached base;
   - `deliver`: the window path and the cached path;
   - `propose`;
   - restart.
   Is `body_root` unambiguous over the codec encodings it hashes?
2. **Is anything that `admit` now refuses something the spec allows,** or a finalized block now classified wrongly (Reject versus Corrupt)?
3. **Eviction.** Does the leaf set keep every cached block's parent cached or committed, and stop at 32 without looping?
4. **Restart.** Is every legitimate WAL state still accepted: handover's kind-1 entry, genesis, and a stop before the WAL prune? Is the stated read bound right?
5. Any new High, panic, unchecked arithmetic or unbounded allocation reachable from a block, the ancestry or the disk.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 600 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
