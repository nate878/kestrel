You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** diff, round 3 of 3, the last (safety code: the signer). Rounds 1 and 2's findings and rulings are in `prompts/reviews/m1-pr9a-codex-findings.md`; check that each fix holds, judge the rulings, and look for anything new. M1 PR 9a, signer provisioning before genesis. Approved spec: `docs/spec/signer.md` (the record table, Open, K1 step 0, K5, K7, K8, AR3); `docs/spec/network.md` D2. Decision 0054, D-1, and its "9a rulings" section.

**Review** `git diff origin/docs/m1-pr9-plan...HEAD -- crates sim`. The spec text was reviewed in two spec rounds; review the code against it.

## Check
1. **Can an unbound key reach signing**, through `start`, `record_vote`, `new_key` or `retire`, including after a crash between any two syncs?
2. **K7 and K8 crash consistency:**
   - `provision_syncs` and `bind_syncs` stop after n syncs; do the tests prove what the spec's "Proved by" lines claim?
   - Is CW `Metadata`'s behaviour on a first sync, when no blob exists yet, handled correctly? Check `check_copies` and `Missing`.
3. **The API restriction:** `bind` exists only on `Provisioned`. Is there any other path to BINDING from an unbound record, for example `new_key` (K6), and is that path correct?
4. **Secrets:**
   - every copy is `Zeroizing`, and `draw()` is shared with K6;
   - no API takes a secret;
   - the `Debug` impls redact.
5. **Open's ordering:** UNBOUND corruptions, the missing record, and stray keys.
6. **The sim changes:**
   - `provision_record` now provisions and binds;
   - P1's K6 case is deleted. Was the deletion right?
   - Does anything still call the removed `Record::create`?
7. Anything the tests claim but do not prove, or that passes vacuously.

## Rules
- Verify against the repository and the pinned Commonware source. Mark anything you cannot verify as "unverified".
- Do not reopen the approved spec or decision 0054.

## Output
Keep it under about 400 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | file:line | issue | evidence | smallest fix.
