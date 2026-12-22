# Codex reviews

One set of files per reviewed change:

- `<branch>-codex.md` or `<branch>-codex-r<n>.md`: the prompt sent to Codex for round n (kept here only before `scripts/codex-review.sh`, which leaves its prompt in `target/codex-review/`);
- `<branch>-codex-r<n>-output.md`: Codex's answer, as received apart from the paths below;
- `<branch>-codex-findings.md`: the findings, each with its fix or answer.

**Moved on 2026-12-21** from `prompts/reviews/` (decision 0055's pull request). File names did not change, so read an old `prompts/reviews/<file>` path as `docs/reviews/<file>`. Old paths remain in two places:

- accepted decisions (0007, 0021, 0035, 0054), which are never rewritten;
- the specs' changelogs, since that pull request changed no spec beyond one scheduling line.

Paths inside the review files themselves were updated, including in saved Codex output.
