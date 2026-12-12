# Codex review, round 2: S4 PR 4c3, the staging marker (diff mode)

**Mode:** diff. Review `git diff e0fbae9..HEAD` (round 1's fixes) in the context of `git diff origin/main...HEAD`. Round 1 and the responses are in `prompts/reviews/s4-pr4c3-marker-codex-findings.md`. Decision 0029 records the design.

**Spec:** `docs/spec/storage.md` Q1, Y1.5 and Y5 (now short rules, owner's style of 2026-12-12; Y5's old text is quoted in decision 0029). CW at `2a4fd93`: `metadata/storage.rs` (`init`, `sync`, `put_sync`).

**Please check:**
1. **Both copies.** After `put_both` (`put_sync` then `sync`), do both CW `Metadata` copies hold the key at `2a4fd93`? Can any later open or write leave only one copy with the ID or marker (for example CW truncating an invalid copy at `init`, then a later fault on the other)? Is any remaining case a silent fallback rather than an error?
2. **Unmarked data.** Is `NotFresh` for "no marker, data present" safe and complete: can any handover path leave data without a marker (crash during removal, during the first or second marker sync, before the first write)? Does `holds_data` (listing only) miss a partition, or treat an empty-but-present partition wrongly?
3. **Creation and sync.** `require_no_id` now refuses any marker (`NotFresh`); `State::sync` refuses another binary's. Any caller hurt by that?
4. **Tests.** Do the new tests check what their names claim? Would writing the marker once, removing the configuration partition first, or destroying unmarked data fail one?
5. **Spec.** Does the trimmed Y5, Q1 and Y1.5 still state every rule the old text did (compare with decision 0029's quote), with each rule's test?

Answer with: a verdict (APPROVE, APPROVE WITH FIXES or REQUEST CHANGES), then findings, each with a severity (High, Medium, Low), the file and line, what is wrong, and a concrete fix. Mark which Mediums change behaviour.
