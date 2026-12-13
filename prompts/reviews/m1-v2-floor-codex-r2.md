You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3 (safety code: storage retention, R3 and Y2).

**What this change is meant to do** (owner decision, 2026-12-13): enforce V2's retention floor. A block's V2 walk reads committed headers down to 12,000 heights below it, and a missing one is corruption (`store/recent.rs`). Before, storage kept only G5's 4-height acknowledgement window below the tip, so the caller's b had to keep V2's window.
- `Kept` is the window retention always keeps. Production has `Kept::V2` (`RECENT_HEIGHTS` = `RECENT_MS / SPACING_MS` = 12,000, which covers `MAX_PENDING_ACKS`). A smaller window exists only via `Kept::for_tests`, behind `test-utils`, which CI job `release_has_no_test_utils` keeps out of release builds.
- `retention(b, tip, kept)`, `Store::prune_retained(b, kept)` and `Handover::begin(.., b, kept)` take it; the hard-coded G5 window is replaced, not added to. Existing tests keep their 4-height window through `Kept::for_tests(4)`.
- Storage R3 and Y2, the execution README and STATUS updated.

**Review** `git diff origin/main...HEAD`.

## Check

1. **Is V2's floor now held on every path?** A prune, a handover's b, restart after an interrupted prune (G4), and a synced node's first blocks after X. Can any header a V2 walk must read be absent while the archive's floor is at or below tip − 12,000? Consider the period rounding (s ≤ b), `SPAN_MAX`'s raise, and a tip below 12,000.
2. **Release builds.** Can production code obtain a `Kept` smaller than `Kept::V2`? Is `Kept::for_tests` unreachable without `test-utils`?
3. **Rules replaced, not added.** Does the new window still give everything G5's window gave (redelivery checks, the tip's parent kept, Y2's non-empty range)?
Round 1 approved with fixes; findings and responses are in `prompts/reviews/m1-v2-floor-codex-findings.md`, the fixes in the commit after 4158ea1.

## Check

1. **Round 1's Medium.** Does bumping the storage format version to 3 make every directory written under the older window refuse to open before anything is read or published (G4)? Is anything else that reads the configuration ID affected (vectors, the handover's staging marker, sync serving)?
2. **Round 1's Low.** Are the docs now exact about where `Kept::for_tests` exists?
3. **Anything round 1 did not cover**, across its checklist.
## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
