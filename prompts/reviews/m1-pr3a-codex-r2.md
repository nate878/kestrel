You are reviewing one change to Kestrel, round 2 of 3. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3. This is safety code: V2's lookup and G4's restart. The change is M1 PR 3a: V2 reads an in-memory index of committed headers (decision 0038).

**Round 1:** round 1's findings and the responses to them are in `prompts/reviews/m1-pr3a-codex-findings.md`. Its fixes are in the last commit, eeb8474:
- `corrupt::archive` classifies `Journal(Runtime(OffsetOverflow))` as corruption;
- the walk starts from the block's bound parent link;
- the crash matrix checks the index;
- the README is corrected.

The second Medium (CW's allocation before the size check) is recorded for the owner as F7, with no Kestrel workaround. Do not reopen it unless it breaks a hard rule.

**Review** `git diff origin/main...HEAD`, focusing on `git show eeb8474`.

## Check

1. Are round 1's fixes correct and complete? Is `OffsetOverflow` ever raised under the archive's journal for anything other than corrupt stored data, such as a caller's own bad argument?
2. Does anything in the whole diff still break V2's equivalence with the deleted archive walk, G4's corruption rules, or the index's bound?
3. Are the responses to the missing tests acceptable?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
