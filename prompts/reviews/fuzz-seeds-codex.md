You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust. The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff (round 1 of at most 1: tooling).

**What this change is meant to do:** the owner approved seeding the fuzz targets: before each nightly run, the job writes the valid inputs of the published vectors into each target's corpus, and no seed files are checked in. `fuzz/seed_corpus.py` maps each fuzz target to the vector fields its decoder accepts, framed as the target reads its input. It fails if a target listed by `cargo fuzz list` has no seeds, or if an entry names no target. `.github/workflows/nightly.yml` runs it between the build and the fuzz runs.

**Review** `git diff origin/main...HEAD`. Read each target in `fuzz/fuzz_targets/` and the vectors the script reads.

## Check

1. **Framing.** For each target, do the seeds match exactly what the target's decoder accepts? Check in particular:
   - the certificate target's committee-size byte, and the certificate cut from a finalization after its proposal (three Commonware varints and a 32-byte payload);
   - the composite target's `role ‖ chain_id ‖ u16 pk_len ‖ pk ‖ u16 sig_len ‖ sig ‖ message`;
   - the proof frames chosen as valid.
2. **Valid inputs only.** Is every seed one the vectors publish as valid, and is any published valid input missed that would reach a path the others do not?
3. **Failure modes.** Does the step fail loudly on a missing vector, a missing key, an unmapped target or a target with no seeds? Is anything written outside `fuzz/corpus/`? Is anything checked in?
4. **Simplicity.** Is anything more than this needs?

Local evidence: with seeds, every target's starting coverage (libFuzzer `INITED cov`, `-runs=0`) rose, from 19–31 to 66–1,161. Whole certificate seeds reach 95, and the same seeds cut by one byte reach 39.

## Rules

- Verify against the repository files. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line | issue | evidence | smallest fix.
3. Anything to simplify: one line each.
