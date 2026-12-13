You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3 (safety code: a storage format).

**What this change is meant to do** (M1 PR 2c2; owner, 2026-12-13: "keep header; kind 1 gains X's finalization"; decision 0036):
- **The WAL entry** becomes `(kind u8, header bytes, changes, receipts, finalization bytes)` in CW's codec (`docs/spec/execution.md`, "WAL entry").
  - Kind 0 is a finalized block written at commit, with no finalization.
  - Kind 1 is X's synced boundary entry: X's header and receipts, no changes, and X's verified finalization naming X.
  - Anything else is corruption.
- **`kestrel-consensus::finalization`** (new) defines `PROPOSAL_MAX`, `FINALIZATION_MAX` and `finalized_block(bytes)`, the block a finalization's coded commitment names. The store uses them, and so does the wallet, through the execution crate's re-export.
- **`Handover::finish(pins, finalization)`** refuses a finalization that does not name X before it writes anything. `Store::synced_finalization()` gives a synced entry's finalization at open (execution AP6).
- **The protocol crate's block bounds** replace the provisional ones (`MAX_RECEIPTS` = `MAX_TXS` + 1). The configuration ID's WAL layout string changes, and its vector is regenerated.

**Review** `git diff m1/pr2c-rebuild-depth...HEAD`. The base branch is reviewed separately; ignore its changes.

## Check

1. **The reader.** Does `finalized_block` decode exactly CW's `Finalization<Scheme, Commitment>` encoding?
   - The proposal: CW `Round`, the parent `View`, and a coded `Commitment` of `COMMITMENT_SIZE` bytes whose block digest is at offset 0.
   - Then Patch 2's certificate, with nothing left over.
   - Check against the vendored `simplex/types.rs` and `types.rs` (`coding::Commitment`). Is `FINALIZATION_MAX` a true bound for every admitted committee? Can any input panic or allocate beyond the bound before it is checked?
2. **The WAL codec.**
   - Is every field bounded on read, the finalization by `FINALIZATION_MAX`?
   - Does `logged` refuse every malformed combination the spec lists?
   - Is a kind-1 entry's finalization checked against its own header's digest, both at restart (`Wal::init`) and in `Wal::get`?
3. **Restart and AP6.** Is `synced_finalization` right for each WAL state: X as the tip, X as the parent, and after G2 step 5 has pruned it? Could a kind-1 entry at the parent height be missed, or one at another height be taken?
4. **The handover.** Does `finish` refuse a wrong, empty or oversized finalization before any write, with nothing left that a later open would accept?
5. **The bounds.** Does anything still assume the old `MAX_RECEIPTS` (403) or `BLOCK_BYTES`? Does the configuration ID change whenever the entry's layout or its bounds do?
6. **Spec and code agree.** Compare `docs/spec/execution.md` (WAL entry), `docs/spec/storage.md` (G2 step 1, Y5 step 4, O-S4) and decision 0036 with the code.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
