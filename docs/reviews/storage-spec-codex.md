# Codex review: storage spec (spec mode)


You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`; the handshake spec will move the pin to a later release, after which storage spec V2 re-runs every S4 vector). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** spec

**What this change is meant to do:** Define spike S4's storage side: the QMDB instance behind state scheme 1, the history MMR and receipt BMT, building and serving proofs, and state and history sync, all on Commonware as shipped. It also corrects two wallet-trust items: QMDB's root bagging, and the receipt's account width. Check especially: Q1's parameter table against the pinned QMDB (`storage/src/qmdb/`, root bagging at `qmdb/mod.rs:252-258`); whether Q3/M2 (merkleized but unapplied batches for unfinalized blocks) and Q4 keep the Finalizing hard rule; P1–P2 (proofs only from the finalized tip, self-checked); Q6's answer that proofs against older roots are neither supported nor needed; Y1–Y2; P4 (Commonware's panic in `exclusion_proof`, accepted by the owner in decision 0024: check that no path reaches it on state that is not already corrupt); and whether the S4 tests plus wallet-trust T1–T12 meet the design's S4 pass bar.

**Attached:**
- `CLAUDE.md`
- the spec pages this touches: `docs/spec/storage.md` (new); `docs/decisions/0024-storage-spec-choices.md` (new; owner decisions O-S1 to O-S3 are settled: review the spec against them, do not reopen them); `docs/spec/wallet-trust.md` (State proof, Receipt, H1, S1–S3, RT, B1, Test plan, Sizes); `docs/decisions/0011`, `0014`, `0021`; `docs/design/kestrel-testnet-plan.md` sections Storage and Build plan (S4)
- Commonware at `2a4fd93`: `storage/src/qmdb/` (mod.rs, current/, any/db.rs), `storage/src/merkle/persisted/full.rs`, `storage/src/bmt/mod.rs`
- spec mode: the full spec draft
- diff mode: the diff, from `git diff main...HEAD`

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
