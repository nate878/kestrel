# Codex review: M1's specs, round 12 (spec mode, last round)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at v2026.11.0, `2a4fd93`; consensus vendored in `vendor/commonware-consensus`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** spec. **Context:** rounds 1–11 and their responses are in `prompts/reviews/m1-specs-codex-findings.md`. After round 11 the owner set process rules (PR #51, not on this branch). Three of them bear on this review:
- **One owner per data:** marshal owns blocks and their durability, finalized or not. Kestrel's store owns state, history and receipts, and never re-checks marshal's block durability.
- **Spec style:** specs state Kestrel's rules only, 1–2 lines plus a test. Commonware line citations belong in decisions.
- **Build, then test edge cases:** once a spec's normal path has no High, it is built, and simulation tests find crash and restart edge cases.

The owner's reading of marshal: the finalize gate resolves only once the block is durable, and `prune_by_view` runs only in `witness_round`, for views more than `view_retention` behind a round whose block is synced and processed. So a pruned view's block is either durable in `finalized_blocks` or never finalizable. On that basis, the acknowledgement hold and the startup and handover waits of rounds 7–10 are removed, B3's harness checks at certification, and execution AP6 starts Simplex from marshal's newest finalization.

**Review** `git diff 2674ff1..HEAD` on branch `m1/specs`: execution AP1–AP6, BV2 and the security argument; storage G1, G5 and Y5–Y6; decision 0034's "Pruning and the finalize vote"; decision 0033's Commonware references and PR plan; and STATUS items 6a and 7.

## Check
1. **The owner's argument.** Verify it against the vendored source, including every path that prunes marshal's cache or skips a write. Is "durable in `finalized_blocks` or never finalizable" correct? Do B3 ("votes finalize only after certification succeeds…") and the Finalizing hard rule hold without the acknowledgement hold?
2. **The deletions.** Did removing a rule break the normal path: proposal, verification, finalization, delivery, commit and publication?
3. **AP6.** Is starting Simplex from the newer of marshal's newest finalization and the kind-1 entry's sound, with marshal taking X's finalization as its start?
4. **Consistency.** Does anything still refer to a removed rule?

## Rules
- Verify against the files and the pinned source. Mark anything you cannot verify as "unverified".
- Do not reopen settled owner decisions unless one breaks a hard rule.
- Label each finding **normal path** or **edge case** (crash, restart, state sync, torn write).

## Output
Keep it under about 800 words.
1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | path (normal or edge) | spec and rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
