# Codex review: consensus Patch 6, a skipped verified write fails (diff mode, round 2)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at v2026.11.0, `2a4fd93`; consensus vendored in `vendor/commonware-consensus`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff.

**What this change is meant to do:** the cache manager's `put_verified` and `put_notarized` store nothing for a block below the view prune floor or in a pruned epoch, yet its handle reported durable, so coded marshal's finalize gate (valid and durable) could resolve on a block that was never stored. The patch makes that handle resolve to `Error::Aborted`, which `Durable::durable` maps to not durable, leaving the gate unresolved without a panic. The owner approved it (consensus spec D1, decision 0034).

**Context:** round 1 and its responses are in `prompts/reviews/m1-patch6-codex-findings.md`; check each fix holds. **Review** `git diff 30935b0..HEAD` on branch `m1/patch6`: the patch file `vendor/commonware-consensus.patches/0006-skipped-verified-write-fails.patch`, the vendored `marshal/core/cache.rs` and its test in `marshal/standard/mod.rs`, the patches README, consensus spec D1 and issue draft 5, and STATUS.

## Check
1. **Correctness.** Does the patch do exactly what D1 says? Does every path through `put_verified` and `put_notarized` that stores nothing now report not durable, and every path that stores (or finds the digest already stored) still report the archive's real sync? Is the recorded `view_floor` a faithful stand-in for the archive's own prune floor, including after a restart and for an epoch with no open cache at the prune?
2. **Callers.** Follow the handle through `persist_verified`, `Mailbox::verified`/`verified_deferred`, the coded `verify` join, the proposer's gate (`marshal/application/gates.rs`) and any other caller. Does any path treat the new `Aborted` as shutdown in a way that stalls something consensus still needs, or panics?
3. **Liveness.** Can a candidate consensus still needs ever be below the floor, so that the gate now stays unresolved where it used to resolve?
4. **Tests.** Does the new test cover both stored-nothing paths and a control? It fails without the patch. Is anything untested?
5. **Vendoring.** Does the patch file apply to the published crate plus patches 3–5 and reproduce the vendored tree (`scripts/vendor-check.sh`)?

## Rules
- Verify against the files and the pinned source. Mark anything you cannot verify as "unverified".
- Do not reopen settled owner decisions unless one breaks a hard rule.

## Output
Keep it under about 600 words.
1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file and line | issue | evidence | smallest fix.
3. Missing tests: one line each.
