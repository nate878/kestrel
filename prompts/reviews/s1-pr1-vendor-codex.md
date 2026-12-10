# Codex review: S1 PR 1, vendored commonware-consensus (diff mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff

**What this change is meant to do:** S1 pull request 1 of 5. Vendor the published `commonware-consensus` 2026.11.0 crate (git `2a4fd93`) into `vendor/commonware-consensus/` with the patch-file layout, and build it through `[patch.crates-io]`. There is no patch yet, so behaviour must not change at all. It adds the F1 check (`scripts/vendor-check.sh`, CI job `vendor-check`) and the F2 upstream-suite runner (`scripts/vendor-upstream-tests.sh`, CI job `vendor-upstream-tests`). It also limits the Windows CI job to crates that build there (decision 0008), and records the supply-chain fallout: a cargo-deny ignore for `paste` and regenerated cargo-vet exemptions. Check especially:
- that `vendor/commonware-consensus/` equals the published crate byte for byte (the `.crate` SHA-256 equals the crates.io index checksum, and `.cargo_vcs_info.json` names `2a4fd93`), and that `vendor-check.sh` would catch any difference: a changed file, an extra or missing file, a patch that does not apply, or the workspace silently resolving the registry crate;
- that `vendor-upstream-tests.sh` runs Commonware's own suite on exactly the vendored source, that its exception mechanism can only skip tests a patch header names (one combined nextest filter), and that it restores the checkout;
- that `.gitattributes` keeps the tree byte-identical on Windows checkouts;
- the Windows job's exclusion, and whether anything else that will depend on Commonware's runtime must be excluded;
- the `paste` advisory ignore (policy: "an ignore entry needs a reason and a linked issue"; the issue is not filed yet) and the vet exemptions, including entries that moved from `safe-to-run` to `safe-to-deploy`.

**Attached:**
- `CLAUDE.md`
- the spec pages this touches: `docs/spec/consensus.md` (State and formats: "Commonware pin and fork"; rules F1–F3), `docs/decisions/0008` (Windows), `docs/decisions/0022` (vendored crate)
- the diff, from `git diff main...HEAD -- . ':!vendor/commonware-consensus' ':!supply-chain' ':!Cargo.lock'` (the vendored tree is the published crate; check it with `scripts/vendor-check.sh` rather than reading it)
- `vendor-check.sh` output and the upstream-suite result from the pull request description

## Check

1. **Correctness against the spec.** In diff mode, does the code do exactly what the spec says, no more and no less? In spec mode, is every rule precise, testable and complete?
2. **Safety.** Does anything weaken a hard rule in `CLAUDE.md`? Pay most attention to:
   - signing durability;
   - quorum;
   - finalizing only executed and stored blocks;
   - signature formats;
   - determinism;
   - corruption handling;
   - bounds on network input.
3. **Failure paths.** Check crash at each write, malformed input, timeouts, resource exhaustion, and differences between Linux and Windows.
4. **Tests.** Does every safety rule touched have a failing-first test, vector or model case? Is anything untested that should be?
5. **Simplicity.** Is anything more complex than it needs to be, or duplicated, or abstracted without two real uses?

## Rules

- Verify against the attached files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1.
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
