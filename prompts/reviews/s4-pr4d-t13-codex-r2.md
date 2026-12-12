# Codex review, round 2: S4 PR 4d, T13 and serving a sync (diff mode)

**Mode:** diff. Review `git diff 77081bc~1..HEAD` (round 1's fixes) in the context of `git diff s4/staging-marker...HEAD`. Round 1 and its responses are in `prompts/reviews/s4-pr4d-t13-codex-findings.md`.

**Spec:** `docs/spec/storage.md` Y6 and T13. CW at `2a4fd93`.

**Please check:**
1. **The batch cap.** Does cutting `max_ops` to `FETCH_BATCH` in `State`'s `Source` keep CW's engine correct (it accepts a short batch and asks again)? Is any other request shape unbounded (the boundary request's pins)?
2. **T13.** Do the exact reasons, the history and member comparisons, and the refetch bound check what the spec's T13 now says? Is the refetch explanation (an undurable tail within one 65,536-operation section) right for CW at `2a4fd93`?
3. **Spec.** Do Y6 and T13 state exactly what the code and the scenario do, each rule with its test?

Answer with: a verdict (APPROVE, APPROVE WITH FIXES or REQUEST CHANGES), then findings, each with a severity (High, Medium, Low), the file and line, what is wrong, and a concrete fix. Mark which Mediums change behaviour.
