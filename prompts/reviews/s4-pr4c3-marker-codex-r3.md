# Codex review, round 3: S4 PR 4c3, the staging marker (diff mode)

**Mode:** diff. Review `git diff 01f44f8~1..HEAD` (round 2's fixes) in the context of `git diff origin/main...HEAD`. Rounds 1 and 2 and their responses are in `prompts/reviews/s4-pr4c3-marker-codex-findings.md`. Decision 0029 records the design and the remaining window.

**Spec:** `docs/spec/storage.md` Q1, Y1.5 and Y5. CW at `2a4fd93`: `metadata/storage.rs` (`init`, `normalize`, `write_next_version`, `sync`).

**Please check:**
1. **Read rewrites both copies.** After `init` on a partition holding a key, do two `sync()` calls put the adopted map in both copies at `2a4fd93`, including after `normalize` truncated an invalid copy and when the other copy holds an older map? Can the rewrite itself, stopped part-way, leave a worse state than before it?
2. **The remaining window.** Decision 0029's Consequences claim each state a damaged newer copy can expose before any read is safe. Is any case missing (creation, marker write, ID write, the rewrite, the stale-marker removal of the configuration partition)?
3. **Tests.** Do `reopened_store_survives_a_stop_between_id_syncs`, `retry_completes_a_marker_in_one_copy` and `stale_marker_outlives_every_leftover` check what their names claim, and would removing the read's rewrite fail them?
4. **Spec.** Are Q1, Y1.5 and Y5 now complete and each rule tied to its test?

Answer with: a verdict (APPROVE, APPROVE WITH FIXES or REQUEST CHANGES), then findings, each with a severity (High, Medium, Low), the file and line, what is wrong, and a concrete fix. Mark which Mediums change behaviour.
