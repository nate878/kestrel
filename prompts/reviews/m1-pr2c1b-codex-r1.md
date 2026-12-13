You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 1 (measurement, docs and tests).

**What this change is meant to do:** it carries out the owner's decision 2 on decision 0034 (no rebuild cap):
- verify at the pin that every ancestor a rebuild executes again is notarized, and cite it in a dated addendum to `docs/decisions/0034-unfinalized-blocks-in-marshal.md`;
- record rebuild depth in the store (`crates/execution/src/store/rebuild.rs`): a gauge, plus a counter and an error-level log past the 32-state cache;
- measure the heap a rebuild holds (`store/rebuild_memory_tests.rs`);
- add sim scenario `sim/src/scenarios/m1_rebuild_depth.rs`, which drops finalize votes for 3 minutes and records the peak depth and the resident memory.

**Review** `git diff m1/pr2c-wal-at-commit...HEAD`. The branch merges `m1/pr2c-wal-at-commit`, which is reviewed separately; ignore its changes.

## Check

1. **The addendum's Commonware claim.** Every rebuilt ancestor carries a quorum notarization under O-C6, and the block's parent digest is that notarized block. Check each cited file and line in the vendored or pinned source. Is any step wrong or unverified?
2. **Does the sim scenario measure what it claims?** Are certified views above the last finalized view an upper bound of a rebuild's depth? Is the notarization assertion sound? Is the RSS reading meaningful as described?
3. **Is the heap measurement sound?** The baseline, what is counted, the full block's size within the cap, and the linearity check.
4. **The addendum's analysis.** The cache keeps the oldest 32 on a straight chain, so past depth 32 every certification rebuilds blocks 33 … d − 1, and a certification at depth d holds d layers. Is that right for the code in `store/commit.rs` (`certify`, `ancestors`, `evict`)?
5. **The metric code.** A panic, a wrong count, or a registration problem (the same name registered twice in one process, for example the store reopened in tests or by the node).

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
