You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3 (safety code: a storage format).

**The change** (M1 PR 2c2, decision 0036): the WAL entry becomes `(kind, header, changes, receipts, finalization)`. Kind 1, X's synced boundary entry, carries X's finalization, which must name X. `kestrel-consensus::finalization` defines `FINALIZATION_MAX` and `finalized_block`. The round-1 prompt, your round-1 review and the responses are in `prompts/reviews/m1-pr2c2-codex-r1.md` and `prompts/reviews/m1-pr2c2-codex-findings.md`.

**Review** `git diff m1/pr2c-rebuild-depth...HEAD`, focusing on the round-1 fixes in `git diff a95e164..HEAD`. The base branch is reviewed separately; ignore its changes.

## Check

1. **High 1's fix.** `finalized_block` now decodes with CW's `Finalization::<Scheme, Commitment<AnyBlock, ReedSolomon<Sha256>, Sha256>>`, where `AnyBlock` is an uninhabited stand-in.
   - Does this accept exactly what CW's own decoder for Kestrel's real commitment type accepts? Compare the vendored `types.rs` `Commitment::read` (which fields it validates, and with which digest types) with the commitment type the node uses (`sim/src/coded/`).
   - Could the stand-in ever be called (`AnyBlock::digest`)?
   - Is `FINALIZATION_MAX` still checked before any allocation?
2. **Medium 2's fix** (`store/recover.rs`). Is every way a synced entry reaches `synced_finalization` now checked against the block it must be? Consider X at the tip and X at the parent.
3. **Medium 3's fix.** Does the configuration ID now change with every bound the WAL codec reads with?
4. **Anything new** in the whole diff that round 1 did not report.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
