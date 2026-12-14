# M1 PR 3a: Codex findings

Safety code: 3 rounds at most. Prompts: `m1-pr3a-codex-r1.md` and later rounds.

## Round 1

Prompt: `m1-pr3a-codex-r1.md`, at commit 36b73f4. Reviewer: Codex CLI 0.172.0 (`codex exec -s read-only`, run locally; tests not run, read-only sandbox). Output, verbatim:

**Verdict: approve with fixes.** With intact production storage, the new walk preserves D-5’s ancestry and rejection order. For a candidate at `h + 1`, the oldest header it can read is `h + 1 − 12,000`, including the first header outside the window. G2 seeds the index at genesis and extends it before publication. Across crash points, G4 uses the durable boundary, repairs the archive tip if needed, and anchors the rebuilt links to the WAL-checked tip. The consuming `commit` leaves no live store if interrupted between `put` and `push`. R3 pruning preserves the production window, and handover finishes through `open`.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [corrupt.rs:46](/home/nate/kestrel-wt/pr3a/crates/execution/src/store/corrupt.rs:46) | A corrupt archive location can escape as `Error::Archive`. | Pinned Commonware skips value verification below the durable marker (`oversized.rs:905`). Reading an interior record whose offset plus size overflows returns `Runtime(OffsetOverflow)` (`paged/view.rs:171`), which Kestrel’s classifier misses. | Map this archive read error to `Error::Corrupt` and include the height. |
| Medium | [archive.rs:171](/home/nate/kestrel-wt/pr3a/crates/execution/src/store/archive.rs:171) | The rebuild’s raw allocation can exceed the codec bounds. | Pinned Commonware passes the on-disk `u32` size into `Glob::get`, which allocates before validating the range, checksum or codec (`glob.rs:137`, `paged/view.rs:211`). A corrupt index can request nearly 4 GiB. | Add a bounded archive read in Commonware that rejects sizes above the encoded entry cap before allocation. |
| Low | [recent.rs:124](/home/nate/kestrel-wt/pr3a/crates/execution/src/store/recent.rs:124) | The walk still hashes its starting parent, contrary to decision 0038. | BV1 already verified `block.header.parent` against `parent.digest()`. | Seed the link with `block.header.parent`. |
| Low | [recover.rs:294](/home/nate/kestrel-wt/pr3a/crates/execution/src/store/recover.rs:294) | The README’s restart read cap is understated. | G4 reads the tip, then rebuild reads it again. Full-window restart makes 12,001 explicit value lookups. Commonware archive initialization also scans retained index records and can verify additional values. | Reuse the checked tip and scope the documented cap to the rebuild. |

**Missing tests**

- Corrupt an interior archive record and require `open` to return contextual `Corrupt`. `index_rebuild_refuses_broken_links` only exercises `push`.
- At 50 ms spacing, certify across the exact 12,000-height boundary before and after reopen. The existing restart test covers a short chain.
- Certify a transaction naming the oldest eligible ancestor after handover. The existing synthetic fixture checks ranges and bypasses V2.
- Assert index contents at the recovered tip in the existing G2 crash matrix.

Test execution is **unverified**. Cargo could not create its build directory on the read-only filesystem.
### Responses

| # | Severity | Finding | Verified? | Action | Rules |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | A corrupt archive offset escapes as `Error::Archive` | **Yes.** At the pin, `Glob::get` calls `read_at(offset, size)`, which returns `Runtime(OffsetOverflow)` when the stored offset plus size overflows (`runtime/src/utils/buffer/paged/view.rs:171`). `corrupt::archive` classified only `BlobInsufficientLength`. The node still stopped, but on a storage fault, not on corruption. The rebuild at `open` now reads interior records, which makes this reachable at every restart. | `OffsetOverflow` under the archive's journal is corruption, for the same reason as `BlobInsufficientLength`: the archive reads only values its index holds. Test first: `archive_variants` gains the case (red, then green). | None added: one more variant under the classifier's existing rule. |
| 2 | Medium | The archive read allocates the on-disk size before any check | **Yes, at the pin** (`storage/src/journal/segmented/glob.rs:137` → `read_at`, which reserves `size` up to 4 GiB before `read_into` checks the range). This is in Commonware, not in 3a, and every archive read has it, proof serving's included. Only a corrupt disk triggers it, and the node then stops either way: the read fails as corruption, or the allocation aborts the process. | **For the owner:** a Commonware fix is an upstream or dependency change. Recorded in STATUS, Open findings (F7). No Kestrel workaround. | None. |
| 3 | Low | The walk hashes its starting parent | Yes. BV1 binds `block.header.parent` to `parent.digest()` before `check_recent` runs. | The walk starts from `block.header.parent`. | None. |
| 4 | Low | The README understates the restart read | Yes: the tip is read twice. | README wording fixed. Reusing the tip would add a special case for one read, so it is not done. | None. |

Missing tests:
- **A corrupt interior record at `open`:** covered by the classifier test (finding 1). Injecting raw bytes into CW's index blob would test CW's framing, not Kestrel's rule.
- **The 12,000-height boundary across a reopen:** `index_rebuild_refuses_broken_links` proves the trim (`first` = 6 after 12,005 heights), and the walk's deepest read is h + 1 − 12,000, the index's `first` when it is full. A full-scale run is V2's sim scenarios, `m1_catch_up` (PR 6) and `m1_state_sync` (PR 8), already named in the spec.
- **V2 after a handover:** the handover fixture's blocks are synthetic, so V2 is `m1_state_sync`'s (PR 8).
- **The crash matrix:** added. `crash_between_wal_qmdb_mmr_publish`'s `assert_at` now checks the index's range and tip link at each recovered tip.

## Round 2

Prompt: `m1-pr3a-codex-r2.md`, at commit 4059c7c. Output, verbatim:

**Verdict: approve with fixes.** For valid production chains, V2 preserves the old walk’s lookup order and first rejection. A candidate at `h + 1` can read as far back as `h + 1 − 12,000`, including the first expired header. G4 rebuilds through the WAL-checked tip before publication. The bound-parent change, README correction, and crash-matrix assertions are correct.

At Commonware `2a4fd93`, `get_index` returns `None` for an absent height. Otherwise it reads the offset and size from the stored record (`prunable/storage.rs:470–489`). Appends derive offsets from the writer’s size (`glob.rs:115–123`). A Kestrel caller’s height cannot supply a bad byte offset, and valid writes are bounded by the archive’s section size and entry limits. The overflow classification is sound here.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | [archive.rs:171](/home/nate/kestrel-wt/pr3a/crates/execution/src/store/archive.rs:171) | Round 1’s corruption diagnostic still lacks the height. | Rebuild propagates `archive.get(height)` directly. `archive_variants` checks the predicate alone. | Include the height in the archive read error. Add a G4 regression with a well-framed wrong interior header. |
| Low | [recent.rs:84](/home/nate/kestrel-wt/pr3a/crates/execution/src/store/recent.rs:84) | Mixed `test-utils` and real certification loses the old M1-format guard. | `deliver_executed` admits prefix-only headers. The old walk returned `Corrupt` when it reached one. The new walk can use its link behind a well-formed M1 parent. | Preserve the M1 length check when V2 consumes an ancestor link. |
| Low | [docs/STATUS.md:594](/home/nate/kestrel-wt/pr3a/docs/STATUS.md:594) | The round 1 response says F7 is tracked in STATUS, where it is absent. | F7 appears in the review files only. | Add the promised tracking entry. |

Deferring full-window certification and post-handover V2 to the planned simulations is acceptable if they explicitly exercise the 11,999- and 12,000-height cases. The current trim, short restart, and synthetic handover tests cover pieces of that behavior. Exact-boundary simulation coverage and test execution are **unverified**. Cargo could not create its build directory in the read-only checkout.
### Responses

| # | Severity | Finding | Verified? | Action |
| --- | --- | --- | --- | --- |
| 1 | Low | The rebuild's corruption error lacks the height | Yes. | The rebuild prefixes a corrupt archive read with `committed block {height}`. A regression with a well-framed wrong interior header would need raw writes into CW's archive. `Index::push`'s link check, proved by `index_rebuild_refuses_broken_links`, refuses one at open. |
| 2 | Low | With `test-utils`, a prefix-only header delivered by `deliver_executed` loses the old M1-length guard | True only under `test-utils`. On the release path, `certify` and `deliver` take real blocks alone (D-3), whose headers decode as M1 before anything is held. So every cached or committed header is M1, and the walk never meets another kind. | No change. Keeping the length check would carry a test-only path's concern into the release code. |
| 3 | Low | F7 is missing from STATUS | Yes: the STATUS edit was part of a command a hook refused, and it never ran. | F7 added under Open findings. |

Round 2 has no High and no behaviour-changing Medium, so there is no round 3 (the owner's process rules). Exact-boundary coverage stays with V2's sim scenarios: `m1_catch_up` (PR 6) and `m1_state_sync` (PR 8). PR 6's carried requirements now list the 11,999- and 12,000-height cases.
