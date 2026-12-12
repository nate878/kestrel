# Codex review of S4 PR 3b (#33), the retained-block archive

Reviewer: Codex (ran tests). Saved verbatim.

**Verdict — request changes.** The commit ordering, boundary repair, and tip protection work as requested. Restart can still accept an archive with missing committed history. I reviewed PR #33 at `98b49d3` against `main` at `d5d9046`. [PR #33](https://github.com/nate878/kestrel/pull/33)

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [recover.rs:185](https://github.com/nate878/kestrel/blob/98b49d3/crates/execution/src/store/recover.rs#L185), R3 | Restart can publish with holes below the tip. | Commonware can truncate an unmarked section at the first invalid value. Kestrel checks the highest index and repairs only `h`. A pre-archive directory also passes the unchanged configuration ID check and opens with only `h` archived. | Check continuity from a durable pruning floor through `h`. Require an explicit backfill or recreation for pre-archive directories. |
| Medium | [recover.rs:197](https://github.com/nate878/kestrel/blob/98b49d3/crates/execution/src/store/recover.rs#L197), R3 | The correct payload under the wrong digest passes recovery. | `get(Index(h))` returns the payload alone. Equality checks all header bytes and receipts, including a wrong payload stored under the right key. | Also require Commonware’s `has_at(h, record.digest)` for the existing entry. |
| Medium | [corrupt.rs:22](https://github.com/nate878/kestrel/blob/98b49d3/crates/execution/src/store/corrupt.rs#L22) | The outer archive classifier is exhaustive, but the nested classification misses disk corruption. | An invalid section blob name produces `InvalidBlobName`. A short frame for an indexed value can produce `BlobInsufficientLength`. Both fall through. `Ordinal` and `Freezer` are unreachable in this archive. | Classify malformed section names and short indexed frames as corruption. Preserve `None` for ordinary lookups outside the retained range. |
| Low | [Storage spec G4 and R3](https://github.com/nate878/kestrel/blob/98b49d3/docs/spec/storage.md#L172) | Two spec statements overstate or misstate the implementation. | G4 still says QMDB commits last. R3’s one-section rounding allowance is measured from `min(b, tip)`, which can be far below `b`. | State the full commit order and describe rounding from the clamped boundary. |

### Verification

- **Tests.** The five `archive_tests` and `torn_writes_inside_syncs_restart` all failed at `059495b` and all passed at `dfb019d`. At `98b49d3`, `cargo test -p kestrel-execution --locked` passed with **69 passed, 0 failed, 3 ignored**. I rebuilt the package at each revision after detecting cross-worktree cache reuse. All worktrees were clean.
- **Commit and WAL.** QMDB commits durably, then `put_sync` completes, then the tip publishes and the WAL prunes below `h − 1`. Certification syncs `h` into the WAL before the boundary can advance to it, so a normal interrupted commit leaves the copy recovery needs. The tests confirm that restart rewrites a missing `h`, rejects a recovered entry above `h`, and rejects differing header or receipt data at `h`. [commit.rs:301](https://github.com/nate878/kestrel/blob/98b49d3/crates/execution/src/store/commit.rs#L301)
- **Crash points.** Starting from an intact archive, the stops through `BeforeBoundary` recover the prior tip before replay or delivery. `AfterBoundary` through `AfterState` recover the new boundary and fill its missing entry. `AfterArchive` and `AfterPublish` validate the existing entry. For torn writes, recovery follows the surviving boundary. Pinned Commonware keeps complete index/value pairs, trims incomplete tails and orphaned values, and reports damage that violates a durable marker. I found no healthy-store refusal under this crash model. [Commonware recovery at `2a4fd93`](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/storage/src/journal/segmented/oversized.rs#L881)
- **Pruning and bounds.** Rounding down `min(b, tip)` keeps the tip’s section and every already-retained height at or above `b`. Later commits and boundary repair stay at or above the floor. Four-height test sections exercise the same math as production’s 1,024. The codec matches the 249–1,024 byte header and 403-receipt limits. Pending copies are bounded by WAL admission. Archive index memory scales with the peak number of retained blocks and depends on the caller pruning. [Archive configuration](https://github.com/nate878/kestrel/blob/98b49d3/crates/execution/src/store/archive.rs#L53)

### Missing tests

- Assert archive contents and absence above the tip at every `POINTS` and `TORN` case, including a torn first write in a new section.
- Cover a missing older entry, a pre-archive directory, and correct boundary bytes under the wrong digest.
- Prune past a tip exactly on a section boundary, then reopen and extend.

### Possible simplifications

- Reuse the WAL’s header and receipt codec bounds and move the owned payload into the archive write to avoid cloning it again.

**Unverified:** The individual guard-removal trials and node-side retention scheduling.
