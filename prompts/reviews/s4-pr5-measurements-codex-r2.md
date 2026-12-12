# Codex review: S4 PR 5, round 2 (diff mode)

**Mode:** diff. Review `git diff s4/t13-sync...HEAD` again. PR 5 is stacked on PR 4d. Round 1's findings and the responses are in `prompts/reviews/s4-pr5-measurements-codex-findings.md`. Since round 1, the commit `Codex round 1 on PR 5: measurements fixed and re-run` changed things.

**Spec:** as in round 1 (`prompts/reviews/s4-pr5-measurements-codex.md`).

**Please check:**
1. Does each round-1 finding's fix hold in `sim/src/measure/` (`million.rs`, `t1.rs`, `receipt.rs`, `mod.rs`)? Check:
   - T1 reply verification;
   - the longest BMT branch;
   - the per-proof eviction checked with `fincore`;
   - the largest block G1 accepts, built as a `Block` and asserted within `MAX_ENTRY_BYTES`;
   - the same-state restarts, and the growth counted over the state log's partitions alone.
2. Do the published numbers match what the code measures and say no more? Check wallet-trust's Sizes rows, the storage spec's rule 4 and Limits introduction, decision 0030, STATUS's PR 5 entry and F5.
3. Is anything new wrong: a child phase that could measure the wrong state, an eviction that cannot work on tmpfs (the RAM run reports its cached bytes), a test that could run in CI?

Answer with: a verdict (APPROVE, APPROVE WITH FIXES or REQUEST CHANGES), then findings, each with a severity (High, Medium, Low), the file and line, what is wrong, and a concrete fix. Mark which Mediums change behaviour.
