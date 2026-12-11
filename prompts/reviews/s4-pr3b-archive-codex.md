# Codex review: S4 PR 3b, the retained-block archive

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** spec and diff, round 1.

**What this change is meant to do:** the second part of S4 PR 3 (proof serving). A node keeps each committed block's header and receipts so receipt proofs can be served after the WAL has dropped the block. This follows the owner's decision (option 1):
- **Storage spec, R3 and State and formats:** a CW `archive::prunable::Archive`, with index = height, key = block digest, and value = (header bytes, receipts). It is pruned in sections of 1,024 heights.
- **G2 gains step 4:** write and sync the archive entry after the QMDB commit and before publication. Publication and WAL pruning become step 5, and WAL pruning is unchanged.
- **G4 gains step 3:**
  - an entry above the boundary is corruption;
  - an entry at the boundary must equal the WAL's header and receipts, or it is corruption;
  - a missing entry at the boundary is rewritten from the WAL.
- **Pruning:** `Store::prune_retained(b)` prunes below min(b, published tip); the node supplies b.
- **Classifier:** archive errors follow it. `RecordCorrupted` and the corrupt journal and metadata variants are corruption; I/O faults are not.

Store-side proof inputs (P4) follow in PR 3c, and the node's limits (P1–P3, P5, P6) in PR 3d.

**Commits** on `s4/archive`:
- `5451a33`: the spec.
- `059495b` (**red**): the archive module, with the store's step 4, step 3 and `prune_retained` stubbed. Six tests fail here:
  - the five `archive_tests`;
  - `torn_writes_inside_syncs_restart`, whose torn points now include the archive sync.

  Check out this commit to verify.
- The next commit: the implementation, the README, the spec wording, and STATUS. Each new guard was mutated away in turn, and a test failed each time.

**Attached:**
- `CLAUDE.md`, `crates/execution/README.md`
- `docs/spec/storage.md` (Scope, State and formats with Retained blocks, Limits, G1–G4, R1–R3, Failure handling, Test plan, Changelog)
- `docs/spec/wallet-trust.md` (RT0–RT5)
- the diff: `git diff main...s4/archive`

## Owner decisions (do not reopen)

1. A CW prunable archive keyed by height, written after the QMDB commit and before publication. On restart, a missing entry for the committed height is rewritten from the retained WAL entry. WAL pruning stays as ruled. Pruned at the retention boundary (2026-12-11).
2. Corruption stops the node; a pruned or out-of-range request is never corruption.

## Check

1. **Crash safety.** Across every stop point (`POINTS`, `TORN`), can restart leave the archive:
   - missing a committed block;
   - holding one above the boundary;
   - holding a torn entry that CW's `init` neither drops nor reports?

   Check CW's prunable-archive recovery for an unsynced `put_sync` (`storage/src/archive/prunable/storage.rs`).
2. **G4 step 3.** Is the WAL entry at h always present when the archive needs it? Is an entry at h that differs from the WAL's always caught, including one under the right key with another value? Could a valid store halt?
3. **Pruning.** Is `prune(min(b, tip))` right given that CW masks `min` to a section start? Can the published tip or anything at or above b be pruned? Can a later `put` fall below the floor, which CW satisfies silently?
4. **Classifier.** Is `corrupt::archive` complete for the variants the prunable archive can return? Is treating `Ordinal` and `Freezer` as not corrupt safe, given that this archive never produces them?
5. **Bounds.** Do the codec config (header 249–1,024, receipts ≤ `MAX_RECEIPTS`) and keeping header bytes and receipts in `Pending` stay within the Limits table and the "Network input" hard rule?
6. **Spec.** Do R3, G2, G3, G4 and the failure rows say exactly what the code does? Is the cfg(test) section size of four acceptable?
7. **Simplify.** Is any part larger than needed?

## Rules

- Verify against the attached files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1.
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
