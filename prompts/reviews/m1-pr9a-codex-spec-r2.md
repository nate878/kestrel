You are reviewing a spec change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** spec, round 2 of 2 (the last). Round 1's findings and their fixes are in `prompts/reviews/m1-pr9a-codex-findings.md`; check that each fix holds, and look for anything new. M1 PR 9a: signer provisioning before genesis. Decision 0054, D-1 (approved by the owner). Plan: `docs/superpowers/plans/2026-12-15-m1-pr9-wallet-cli-and-devnet.md`, 9a. Background: decision 0051, Consequences (the circularity: K6 binds the chain ID in the same write that makes the key, but the chain ID is the hash of a genesis that names the keys).

**Review** `git diff origin/docs/m1-pr9-plan...HEAD -- docs/spec`. Read `docs/spec/signer.md` and `crates/signer/src/` for context.

## The change
- The signer record gains key 3, UNBOUND, with an empty value.
- **K7 (provision):** on an empty partition, the node draws a key and writes KEY and UNBOUND in one write, returning only the public key. No API takes or returns a secret.
- **K8 (bind(c)):** only provisioning calls it, on the record K7 made there. On KEY with UNBOUND, one write removes UNBOUND and writes BINDING = (c, 0, 0). Any other record is refused, and an interrupted provisioning is discarded whole.
- **K5** removes UNBOUND with KEY.
- **K1 step 0:** UNBOUND stops the node, and the key is kept.
- **Open:** UNBOUND without KEY, and UNBOUND with BINDING, are corruption.
- **Network D2:** devnet init runs K7, then builds the genesis from the exported keys, then runs K8.

## Check
1. **Can an unbound key ever sign**, or reach Simplex, by any path? Consider K1's order, K5 and K6 on an unbound record, and a crash inside K7's or K8's two syncs.
2. **Rollback and copying.** Is a record rolled back to its KEY-with-UNBOUND state (after the key voted), then bound again, any worse than the gaps the spec already accepts (AR2, AR3, AR4, F1)? Is a copied unbound record any worse? Who may call K8, and should the spec say so?
3. **Crash consistency of K7 and K8** under the Writes rule: two syncs of CW `Metadata`, one per copy. Can any interleaving produce a state that Open or K1 misreads? Is K8's no-op case the right one?
4. **Is K1 step 0's "stop, keep the key" right,** rather than retiring the key?
5. **Lean spec (process rule 6):** is each rule 1–2 lines plus its test? Is anything redundant? Could a rule be deleted, for example K1 step 2, now that KEY without BINDING has no writer? Name what it would cost.
6. **Consistency:** the record table, the state list, Open, Writes, T1, P1, network D2 and the changelogs agree.

## Rules
- Verify against the repository and the pinned Commonware source. Mark anything you cannot verify as "unverified".
- Do not reopen decision 0054's approved design (UNBOUND as a record key, no import API).

## Output
Keep it under about 400 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | spec:line | issue | evidence | smallest fix.
