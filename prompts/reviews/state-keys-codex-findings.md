# Codex findings: tagged state keys (#59)

Each round verbatim, then the responses.

## Round 1 (commit d263615), verbatim

## Verdict

**Approve with fixes.** The tagged derivation closes the original alias. The two tags are distinct and prefix-free. Each `(record kind, account hash)` pair produces a distinct SHA-256 input, so sharing a state key would require a SHA-256 collision. The store and wallet use the same derivation, the node self-check calls the wallet verifier, and the proof’s `account` field still carries the account hash.

## Findings

| Severity | File or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | [handover_tests.rs:34](/home/nate/kestrel-wt/review/crates/execution/src/store/handover_tests.rs:34) | The store handover fixture still writes raw account hashes. | It imports `big_block` from the generic State fixtures, which uses the raw `key(account)` and mixes those writes with tagged genesis records. | Generate the handover updates with the store fixture’s tagged key helper. |
| Low | [Wallet-trust S1 and S3](/home/nate/kestrel-wt/review/docs/spec/wallet-trust.md:422) | S1 leaves `key` implicit, and S3 still stages once per account. | Scheme 1 commits both record kinds. A single account can contribute two mutations. | Define S1’s `key` as the tagged balance key for both proof kinds. Say “each touched state key” in S3. |
| Low | [Decision 0035:18](/home/nate/kestrel-wt/review/docs/decisions/0035-tagged-state-keys.md:18) | The claim that S4 measurements stay unchanged is unsupported. | The vectors retain their lengths, but tagged keys change ordering and can change the neighbours and proof paths sampled by S4. | State that the wire layout and key width stay fixed. Qualify the S4 measurements as historical. |

Pinned Commonware `2a4fd93` authenticates the exact key in a presence proof. A proof of a value under a raw account hash or a key-record key therefore fails S1. An exclusion proof can validly cover several keys in the same interval, or every key in an empty database. It succeeds only when it proves absence of the derived balance key.

The vectors’ account fields, root commitments, mutations, and absence endpoints match their descriptions. `wrong-key` exercises the account-field mismatch. Full vector replay and Rust test execution are **unverified** because Cargo could not create its build directory. Formatting and diff checks passed.

Storage format **v2 can stay** under the stated premise. This defines the first ledger record-key format, and the QMDB and WAL encodings are unchanged. Decision 0035’s rationale should refer specifically to ledger directories, since test fixtures have written synthetic records.

## Missing tests

- Add a key-record presence proof with the matching account field and root to `untagged_key_is_refused`, which currently covers raw-key presence only.
- Land `every_state_key_is_tagged` with PR 2a and include the original alias in genesis. `state_tags_are_unique` checks the listed tags and sample derivations. The writer invariant remains **unverified**.

## Anything to simplify

- Use `account(i)` and `balance_key(i)` consistently in fixtures. Several node request tests still pass the tagged fixture `key(1)` as the account.
## Round 1 responses

Approved with fixes, all Low. Applied without another round (process rule 4).

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | Low | The handover fixture writes raw account hashes | **Applied.** `handover_tests::chain` tags `big_block`'s keys as balance keys. |
| 2 | Low | S1 leaves `key` implicit; S3 stages "each touched account" | **Applied.** S1 says that in both proof kinds `key` is the tagged balance key, derived by the wallet. S3 says "each touched state key". |
| 3 | Low | Decision 0035 claims S4's measurements are unchanged | **Applied.** It states that the wire layout and key width are unchanged and that S4's sizes are historical. The storage-version premise is now about ledger data directories. |
| — | Missing test | `untagged_key_is_refused` covers only the raw key | **Applied.** It also refuses a presence proof for the account's key-record key. |
| — | Missing test | `every_state_key_is_tagged` | Lands with 2a (#58), with the original genesis alias as a case. |
| — | Simplify | Node request tests pass `key(1)` as the account | **Applied.** They pass `account(1)`. |

Rules added: execution A2 (one tag per record kind, no raw keys). Rules removed: none. A2 replaces an implicit rule (the balance leaf under the account hash) rather than adding a check on top of it.
