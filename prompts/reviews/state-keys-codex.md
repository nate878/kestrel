You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** spec and diff (round 1 of at most 2).

**What this change is meant to do:** fix a High Codex found on M1 PR 2a (`prompts/reviews/m1-pr2a-codex-findings.md`, finding 1). A balance leaf under the raw account hash can sit at another account's key-record key, `H("KESTREL-KEYS", account hash)`. The owner's rule (2026-12-12): every state key is `H(unique tag, …)`, one tag per record kind, no raw keys, and M3's staking records follow it.
- Execution spec A2 and decision 0035 state the rule. Wallet-trust scheme 1's key becomes `H("KESTREL-BALANCE", account hash)`.
- `kestrel_protocol::state::Record` lists every kind and its tag. `kestrel_execution::state::record_key` builds a key from it.
- `Store::state_inputs(account)` proves the account's tagged balance key. `StateProof::verify(state_root, account)` verifies against that key. The proof's `account` field is still the account hash.
- Test fixtures (store, wallet, node, sim) store under tagged keys. The wallet's vectors are regenerated.
- `every_state_key_is_tagged`, named in A2, arrives with M1 PR 2a, the first code that writes account records.

**Review** `git diff origin/main...HEAD`. Read:
- `docs/spec/execution.md` (Definitions, A1, A2);
- `docs/spec/wallet-trust.md` (State proof, scheme 1, S1);
- `docs/decisions/0035-tagged-state-keys.md`.

## Check

1. **Does the rule close the alias?** Can any record of one kind still sit under a key another kind, or another account, can reach without a SHA-256 collision? Are the tags distinct and prefix-free, and is `H(tag ‖ 32 bytes)` injective across the kinds?
2. **One derivation.** Is the balance key derived in exactly one way on every path: the store's proof inputs, the wallet's verifier, the node's self-check, and the fixtures and vectors? Is any raw account hash still used as a state key outside the generic `State` layer's own tests?
3. **Wallet-trust S1.** Does a proof for the raw account hash, or for another kind's key, fail? Do the regenerated vectors still mean what their descriptions say?
4. **Specs.** Are A2, scheme 1's key and decision 0035 exact, short and consistent? Does the storage spec need a format-version change (storage, Storage configuration ID), given that no build has written account records yet?
5. **Tests.** Do `state_tags_are_unique` and `untagged_key_is_refused` prove what A2 and S1 claim?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 600 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
