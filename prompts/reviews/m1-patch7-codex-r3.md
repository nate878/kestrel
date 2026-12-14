# Codex review: consensus Patch 7, at most 16 certification gates (diff mode, round 3, the last in the budget)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at v2026.11.0, `2a4fd93`; consensus vendored in `vendor/commonware-consensus`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff.

**What this change is meant to do:** CW's coded marshal keeps every deferred verification's gate until a certification claims its round, a finalization passes it, or its epoch retires. So during a finality stall the verifications of views that are not certified accumulate without bound (F6's O5). Patch 7 keeps at most 16 gates in `Gates` and drops the lowest round's when one more is registered; the task behind it stops at its next wait, and certifying that round later verifies from the block's embedded context, as after a restart. The owner chose this root-cause fix (decision 0044, consensus spec E1).

**History:** rounds 1 and 2 approved with fixes (`prompts/reviews/m1-patch7-codex-r{1,2}-output.md`); the answers and fixes are in `prompts/reviews/m1-patch7-codex-findings.md`. Check that the Medium's answer holds (no notarization at a later round for a non-boundary re-proposal can form with less than one-third Byzantine), and that the fixes are right.

**Review** `git diff origin/main..HEAD`, focusing on the last commit, on branch `m1/patch7-gate-cap`: the patch file `vendor/commonware-consensus.patches/0007-gate-cap.patch`, the vendored `marshal/application/gates.rs`, `marshal/coding/marshaled.rs` (test accessor) and `marshal/coding/mod.rs` (test), decision 0044, consensus spec E1 and issue draft 6, the upstream issue and PR offer in `docs/research/cw-dropped-verification-*`, the patches README and STATUS.

## Check
1. **Safety.** Can dropping a gate ever make a certification succeed that would not have, or let a finalize vote go out without the block verified and durable (root `CLAUDE.md`, Finalizing)? Check every path that consumes a gate: `claim`, `gates::drive`, coded and standard `certify`, inline `certify`, `relay::broadcast` and `stage`.
2. **Liveness.** Can the cap drop a gate certification still needs and leave a round unable to certify (not merely re-verified)? Consider the leader's own staged proposal, re-proposals at an epoch boundary, a certification already in progress, and a restart.
3. **Bound.** Does every path that registers a gate go through the cap? Does each dropped task really stop (cite the `closed()` selects), and what work, if any, continues after it?
4. **N.** Is the measurement in decision 0044 sound for choosing 16? What would make a claimed round find its gate dropped in practice?
5. **Tests.** Both new tests fail without the cap. Do they prove E1? Is anything untested?
6. **Vendoring and upstream.** Does the patch file reproduce the vendored tree (`scripts/vendor-check.sh`)? Does the offered PR match the patch?

## Rules
- Verify against the files and the pinned source. Mark anything you cannot verify as "unverified".
- Do not reopen settled owner decisions unless one breaks a hard rule.

## Output
Keep it under about 600 words.
1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file and line | issue | evidence | smallest fix.
3. Missing tests: one line each.
