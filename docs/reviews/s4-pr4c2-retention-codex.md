# Codex review: S4 PR 4c2, retention bounds (diff mode)

**Mode:** diff. Review `git diff origin/s4/sync-activate...HEAD`. This PR is stacked on PR 4c (#42). It changes:
- `crates/execution/src/store/mod.rs`: `Retention`, `retention(b, tip)` and the cap in `prune_retained`, which now returns `(Store, Retention)`;
- `crates/execution/src/store/archive.rs`: the production section, 1,024 → 65,536 heights;
- `crates/execution/src/state/config.rs`: the configuration ID gains the archive's section, the history journal's nodes per blob and the state log's operations per section;
- `crates/execution/vectors/state-genesis-root.json`: the new ID;
- tests: `store/prune_tests.rs` (two new), `state/tests.rs` (`qmdb_config_pinned`), and the changed `prune_retained` call sites;
- `docs/spec/storage.md`: R3, the Limits table, the ID's encoding, Y5 and its step 8, and the changelog; `docs/spec/wallet-trust.md` RT1.

**Spec:** `docs/spec/storage.md`: R3, Y5 (step 8), Q1 and Limits. CW is pinned at v2026.11.0: `archive/prunable` (Indexing, Memory Overhead), `journal/segmented`, `merkle/persisted/full.rs`.

**Owner decisions (2026-12-12):**
1. The runtime's retention also stays within `SPAN_MAX` heights, with an alarm if 7 days would exceed it, so a new node can always sync from any honest node.
2. Archive sections grow so full retention needs at most a few hundred files. Sections must still fit within the 2¹⁸-block pruning period. The configuration ID is updated; this is fine before launch.

**Please check:**
1. **The cap.**
   - Is `retention` right at every boundary, including tips below `SPAN_MAX` and the largest tip?
   - Does `prune_retained` use the raised b everywhere, and is the report correct when b is past the tip?
   - Does the claim "every honest node whose published tip is X holds b … X" follow from R3 as written?
2. **Sections.**
   - With 65,536-height sections, does anything in R3, G4 (the floor, restart checks), the handover (archive reuse, `put_all`, floors in a section's middle) or proof serving depend on the old size?
   - Is CW's per-section memory (the position vector from the section's start, write buffers) as step 8 states?
   - Are the counts right: at most 68 sections, and 136 files, under the cap?
3. **The ID.**
   - Do the three sizes fully determine where data sits on disk?
   - Is any other node-local size that does so still missing from the ID?
4. **Tests.** Do they check what their names claim? Would a `prune_retained` that ignored the cap fail one?

**Output** (about 400 words at most):
1. Verdict: approve, approve with fixes, or request changes.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix. An empty table is fine.
3. Missing tests: one line each.
