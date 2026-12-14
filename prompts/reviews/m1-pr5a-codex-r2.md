You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; the storage and runtime crates are in `~/.cargo/registry/src/*/commonware-{storage,runtime}-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3. This is safety code: key retirement and the signer record.

**Round 1** rejected with one High (`prompts/reviews/m1-pr5a-codex-r1-output.md`). The findings and their dispositions are in `prompts/reviews/m1-pr5a-codex-findings.md`. The owner decided the High on 2026-12-13 (decision 0040, D-4):
- every signer-record write (K3, K5, K6 step 3) syncs twice, so both `Metadata` copies match. This general rule replaces K5's own second sync;
- the residual (a stop between a write's two syncs, followed by damage to the newer copy) is folded into open finding F1;
- F1's upstream fix must also cover `Metadata`'s silent fallback (issue draft 1 in `docs/spec/consensus.md`).

That decision is settled; do not reopen it. Other changes since round 1:
- `open` accepts only CW's `left` and `right` blobs, and needs one non-empty copy;
- `new_key` checks the handle before drawing;
- the tests use a test secret with no repeated byte, and look for any 8-byte remnant.

**What the whole change does** (M1 PR 5a; plan `docs/superpowers/plans/2026-12-13-m1-pr5-signer.md`; signer spec Signer record with its Open and Writes rules, K0's M1 line, K5, K6 steps 1–3, F1; network D2; decision 0040): `kestrel_signer::Record<E>`, the signer record on CW `Metadata`, with:
- strict decoding;
- `create` for provisioning only;
- `open`, which never creates;
- `retire` (K5);
- `new_key` (K6 steps 1–3, a key drawn from the runtime context).

**Review** `git diff origin/main...HEAD`, focusing on `git diff 9312d98^..HEAD` (round 1's fixes and D-4).

## Check

1. **D-4 in code.**
   - Does every write go through `commit` (two syncs)?
   - Does CW's sync really write the other copy on the second sync, for a put, a removal and a write after a reopen (CW `metadata/storage.rs` sync: the `modified` sets and `key_order_changed`)?
   - Does `every_write_survives_one_damaged_copy` prove it for each write and each copy, and could it fail?
2. **Round 1's fixes.**
   - Does `open` now refuse every lost-record shape: no partition, stray blobs, and empty copies?
   - Can a legitimate record be refused? Check `create`, whose first sync must leave one non-empty copy.
3. **Spec and docs.**
   - Do the Writes rule, K5's new steps, K6, K3's wording, F1 and the failure table say exactly what the code does?
   - Do decision 0040 D-4, the consensus spec's issue draft, STATUS's F1 entry and the README match?
   - Are the rules added and removed stated correctly?
4. **Anything new:** panics reachable from disk input, unzeroized copies Kestrel holds, and errors without context.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (D-1 to D-4) unless they break a hard rule.

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
