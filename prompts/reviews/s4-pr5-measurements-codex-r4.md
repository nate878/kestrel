# Codex review: S4 PR 5, round 4 (diff mode)

**Mode:** diff. Review `git diff s4/t13-sync...HEAD` again. PR 5 is stacked on PR 4d. Rounds 1 to 3, with their responses, are in `prompts/reviews/s4-pr5-measurements-codex-findings.md`. Since round 3, the commit `Codex round 3 on PR 5: the run in RAM fails if Linux swaps` changed things. Owner, 2026-12-12: the in-RAM run is the result, and drive runs are observations on one consumer SSD, not a pass bar; do not ask for a drive rerun.

**Spec:** as in round 1 (`prompts/reviews/s4-pr5-measurements-codex.md`).

**Please check:**
1. Does each round-3 finding's fix hold? Check the swap check in `sim/src/measure/million.rs` and the wording in wallet-trust, decision 0030, STATUS and `sim/README.md`. Round 2's fixes, for reference:
   - no cold sample is taken with a resident page, and tmpfs runs in RAM mode;
   - growth runs on the pruned state before the near-cap batch, and divides by the updates made;
   - the near-cap batch is named and scoped as such.
2. Do the published numbers match what the in-RAM run measures and say no more, and are the drive figures labelled as observations? Check wallet-trust's test-plan introduction and Sizes rows, the storage spec's rule 4 and Limits introduction, decision 0030, STATUS's PR 5 entry and F5.
3. Is anything new wrong: a child phase that could measure the wrong state, an eviction that cannot work on tmpfs (the RAM run reports its cached bytes), a test that could run in CI?

Answer with: a verdict (APPROVE, APPROVE WITH FIXES or REQUEST CHANGES), then findings, each with a severity (High, Medium, Low), the file and line, what is wrong, and a concrete fix. Mark which Mediums change behaviour.
