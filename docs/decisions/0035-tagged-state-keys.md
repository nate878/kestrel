# 0035: Every state key is tagged by its record kind

Date: 2026-12-12
Status: accepted (owner, 2026-12-12: "Make it a rule: every state key is H(unique tag, …), with one tag per record kind, and no raw keys. … M3's staking records follow the same rule.")

## Context
Wallet-trust scheme 1 put an account's balance leaf under its raw account hash, and the execution spec put its key record under `H("KESTREL-KEYS", account hash)`. Both are 32-byte keys in one QMDB, and any 32-byte value can be a recipient. Codex (M1 PR 2a, round 1, `prompts/reviews/m1-pr2a-codex-findings.md`) found the collision. A transfer to `H("KESTREL-KEYS", victim)` writes a balance leaf over the victim's key record. Every validator then reads the record as malformed and stops, which halts the chain. If the victim has no keys yet, the planted leaf is overwritten by the victim's first send. A canonical genesis can do the same, with no hash collision needed.

## Decision
Every state key is `H(tag, …)` with one tag per record kind. No tag is a prefix of another, and no record sits under a raw key (execution spec A2). The balance leaf moves to `H("KESTREL-BALANCE", account hash)`. The key record stays at `H("KESTREL-KEYS", account hash)`. M3's staking records each take their own tag. `kestrel_protocol::state::Record` lists every kind and its tag. The wallet derives the balance key from the account hash before it verifies a state proof. The proof's `account` field is unchanged.

## Alternatives considered
- Keys inside the balance leaf, under the raw account hash: a single key per account, but balance proofs for accounts that have sent grow by about 1.4 KB. This reverses why the key record is stored apart (decision 0024).
- Check for overwrites at execution: this leaves aliasing on reads, and every new record kind needs another check.

## Consequences
- Two record kinds can share a key only through a SHA-256 collision. A new record kind is one variant and one tag, checked by `state_tags_are_unique` and `every_state_key_is_tagged`.
- The wallet's state-proof vectors are regenerated. The proof format, its sizes and S4's measurements are unchanged, because the key is still 32 bytes.
- The storage format version stays 2. No build has written account records yet, since the ledger first arrives in M1 PR 2a, so no data directory holds the old keys.
