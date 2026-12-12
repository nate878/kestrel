# Codex review: S4 PR 3b, the retained-block archive

This is a code review of my own project, Kestrel: a small proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`. Please treat its hard rules as fixed.

**Mode:** spec and diff, round 1.

**What this change does:** the second part of S4 PR 3 (proof serving). A node keeps each committed block's header and receipts, so receipt proofs can still be served after the write-ahead log (WAL) has dropped the block. This follows my decision to use Commonware's prunable archive.
- **Storage spec, R3 and "Retained blocks":** a CW `archive::prunable::Archive`, with index = height, key = block digest, and value = (header bytes, receipts). It is pruned in sections of 1,024 heights.
- **G2 step 4 (new):** after the QMDB commit and before publication, the block's entry is written and synced. Publication and WAL pruning become step 5, and WAL pruning is unchanged.
- **G4 step 3 (new), on restart:**
  - an entry above the committed height is treated as corruption;
  - an entry at the committed height must equal the WAL's header and receipts;
  - a missing entry at the committed height is rewritten from the WAL, which still holds that block.
- **Pruning:** `Store::prune_retained(b)` prunes below min(b, published tip); the node will supply b.
- **Classifier:** archive errors follow the existing corruption classifier.

Store-side proof inputs (P4) come in PR 3c, and the node's request limits (P1–P3, P5, P6) in PR 3d.

**Commits** on `s4/archive` (diff: `git diff main...s4/archive`):
- `5451a33`: the spec change.
- `059495b` (**tests first**): the archive module, with the store's new steps stubbed. Six tests fail at this commit:
  - the five tests in `store/archive_tests.rs`;
  - `torn_writes_inside_syncs_restart`, whose torn-sync points now include the archive write.
- `dfb019d`: the implementation, the README, the spec wording and STATUS. Each new check was removed in turn, and a test failed each time.
- `019d0a0`: a merge of `main`, with a STATUS conflict only.

**Attached:**
- `CLAUDE.md`, `crates/execution/README.md`
- `docs/spec/storage.md` (Scope, State and formats with Retained blocks, Limits, G1–G4, R1–R3, Failure handling, Test plan, Changelog)
- `docs/spec/wallet-trust.md` (RT0–RT5)
- the diff

## Decisions already made (please don't reopen)

1. A CW prunable archive keyed by height, written after the QMDB commit and before publication. On restart, a missing entry for the committed height is rewritten from the WAL. WAL pruning stays as specified. The archive is pruned at the retention boundary.
2. Corruption stops the node; a request for pruned or out-of-range data is never treated as corruption.

## Questions for the review

1. **Restart after a stop.** For each stop point in the tests (`POINTS` in `crash_tests.rs`, `TORN` in `restart_tests.rs`), does restart always end with the archive:
   - holding every committed block from the pruned floor up;
   - holding nothing above the committed height;
   - holding no partially written entry?

   How does CW's prunable-archive recovery treat a `put_sync` that did not complete (`storage/src/archive/prunable/storage.rs`)?
2. **G4 step 3.** Is the WAL entry for the committed height always available when the archive entry has to be rewritten? Does the equality check catch every entry at that height that is not the committed block, including one stored under the right key? Could a healthy store ever be refused?
3. **Pruning.** Is `prune(min(b, tip))` correct given that CW rounds `min` down to a section start? Is the published tip, and everything at or above b, always kept? Could a later write fall below the pruned floor, where CW stores nothing?
4. **Classifier.** Does `corrupt::archive` cover every error variant the prunable archive can return? `Ordinal` and `Freezer` are treated as not corrupt because this archive never returns them. Is that sound?
5. **Bounds.** Do the codec config (header 249–1,024 bytes, receipts ≤ `MAX_RECEIPTS`) and keeping each certified block's header and receipts in memory until commit stay within the Limits table and the bounded-memory rule?
6. **Spec agreement.** Do R3, G2, G3, G4 and the failure rows describe exactly what the code does? Is a section size of four in tests (`cfg(test)`) acceptable?
7. **Simplicity.** Is any part larger than it needs to be?

## Guidelines

- Check claims against the attached files and the pinned Commonware source.
- Mark anything you could not check as "unverified".
- Please don't suggest protocols that need n ≥ 5f+1.
- Please don't reopen settled decisions unless one conflicts with a hard rule.

## Output

About 800 words at most.

1. Verdict: approve, approve with fixes, or request changes.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Possible simplifications: one line each.
