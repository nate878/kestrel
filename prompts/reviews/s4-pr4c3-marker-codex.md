# Codex review: S4 PR 4c3, the handover's staging marker and F4's remaining files (diff mode)

**Mode:** diff. Review `git diff origin/main...HEAD`. This PR follows #43 (PR 4c2, merged). It changes:
- `crates/execution/src/store/handover.rs`: `begin` reads the staging marker; if it is missing or not this binary's ID, `remove_leftovers` removes every partition in `PARTITIONS`, whole and unread, then the marker is written and synced;
- `crates/execution/src/state/config.rs` and `state/mod.rs`: the marker under Metadata key 1 beside the ID (`staging`, `write_staging`, `State::staged_here`, `State::mark_staging`); the format version 1 → 2; the history journal's blob and the state log's section 4,096 → 65,536 (`PRODUCTION_ITEMS_PER_SECTION`; tests keep 4,096-operation state sections, as they keep 4-height archive sections);
- `crates/execution/src/store/mod.rs`: `Error::Remove`;
- `crates/execution/vectors/state-genesis-root.json`: the new ID;
- tests: `store/handover_marker_tests.rs` (new), `state/tests.rs` (`qmdb_config_pinned`), `store/handover_tests.rs` (the hole case now sets this binary's marker first);
- `docs/spec/storage.md`: Y5 step 0, steps 2, 6 and 8, Y1.5, the ID's text, Limits and the changelog; `docs/STATUS.md`; the crate README.

**Spec:** `docs/spec/storage.md`: Y5 (step 0), Y1.5, Q1 and Limits. CW is pinned at v2026.11.0: `journal/contiguous/{variable,blobs,checkpoint}.rs`, `metadata/storage.rs`, `runtime` `Storage::remove`.

**Owner decisions (2026-12-12):**
1. Staging marker: keep it minimal and reuse the existing config ID. `Handover::begin` writes the config ID into staging first (synced); on retry, a missing or mismatched marker means destroy all handover leftovers before starting. No new format or file type beyond that. Drop the "operator wipes" requirement. Test-first: interrupted handover + different config ID → leftovers discarded, never opened or reused.
2. F4: the history journal and the state log both move to 65,536 items per file. Update the config ID.

**Please check:**
1. **Completeness.** Does `PARTITIONS` name every partition any handover step, CW's state sync, history sync, archive, WAL or boundary store can write under the node's prefix at `2a4fd93`, including CW-derived and legacy names? Can anything left outside it be opened by a later step and reused or stop the node?
2. **Never opened.** Between `begin`'s start and the marker write, is any leftover other than the configuration partition opened? Is the configuration partition safe to open under another format?
3. **Ordering and crashes.** Is every removal durable before the marker is written, on CW's tokio and deterministic storage? Does a crash at any point (during removal, before or after the marker's sync) leave a state the next `begin` handles correctly? Does a matching marker still reuse exactly what Y5 steps 2 and 6 allow?
4. **Interaction with other paths.** `Store::create` (Q1, `NotFresh`), `State::sync` (`require_no_id`), a directory that holds an ID, a configuration partition whose two copies are both corrupt (CW Metadata then reads as empty). Does the marker change what any of them does?
5. **F4.** With 65,536-item history blobs and state sections, does anything in R3's pruning, G4, the handover's memory bound (step 8), the sync's resume (Y1.5's new two-section bound) or the proofs depend on the old size? Is the test-only 4,096 state section a sound stand-in, as the archive's 4 is?
6. **Tests.** Do they check what their names claim? Would a `begin` that opened the archive before removing it, missed one partition, or wrote the marker before removing, fail one?

Answer with: a verdict (APPROVE, APPROVE WITH FIXES or REQUEST CHANGES), then findings, each with a severity (High, Medium, Low), the file and line, what is wrong, and a concrete fix.
