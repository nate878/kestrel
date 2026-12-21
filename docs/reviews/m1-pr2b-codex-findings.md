# Codex findings: M1 PR 2b, transfer validity, effects, fees and receipts (#60)

Each round verbatim, then the responses.

## Round 1 (commit 798e055), verbatim

**Verdict — approve with fixes.** V1 and V3–V6 run in order on the running state. The fee formula, first-send keys, final writes, and receipt encoding match the spec for valid parent state. The main fix is to detect a missing genesis payout before a transfer can recreate it.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [execute.rs:211](/home/nate/kestrel-wt/review/crates/execution/src/ledger/execute.rs:211), Genesis state | A transfer can mask a missing payout leaf. | Genesis creates every payout leaf. If the selected payout is absent from the parent, E2 treats it as a new recipient, charges a creation fee, and creates its leaf. The end-of-block lookup then succeeds. An untipped transfer to that payout also succeeds. | Check that the selected payout exists in the parent view before executing transfers. Return the existing `PayoutMissing` error if absent. |
| Low | [effects_tests.rs:143](/home/nate/kestrel-wt/review/crates/execution/src/ledger/effects_tests.rs:143), E4 / H5 / Review Focus 1 | The coincidence test checks receipt mentions but leaves balance reconciliation untested. | When sender, recipient, and payout are the same, the transfer receipt alone satisfies `.any(...)`. A missing tip credit and tip receipt can pass this case. | Sum receipt deltas per account, using both sides of a self-transfer, and compare with observed balance deltas. Assert the tip receipt is last. |
| Low | [genesis_tests.rs:246](/home/nate/kestrel-wt/review/crates/execution/src/genesis_tests.rs:246), A2 | The named state-tag test covers genesis writes only. | `changes_are_final_values` checks the execution key set using the same ledger key helpers as production. A regression in a helper would also change the expected keys. | Check the execution write set against independently derived tagged keys, including sender keys, a new recipient, and the payout. |

`get_at` uses the correct Commonware API. At `2a4fd93`, `qmdb/current/batch.rs:1230–1247` delegates to `qmdb/any/batch.rs:3312–3335`. It checks the applied commitment, searches the batch and retained ancestor diffs newest first, then falls back to the database. An incompatible applied commitment returns `StaleRead`. Kestrel preserves that error and keeps malformed account records on the outer error path. Balance, nonce and fee arithmetic are checked. The decoded block bounds receipt and overlay growth, and the QMDB codec bounds decoded values to 4,096 bytes. Commonware’s database fallback has an invariant panic if an indexed location decodes as a non-update (`qmdb/any/db.rs:382–387`). Reachability through ordinary disk corruption is **unverified**.

**Missing tests**

- Missing parent payout used as a recipient, with and without a tip. Both should return the outer error.
- H5 balance reconciliation for every coincidence case, plus a later transaction that cannot spend tips earned earlier in the same block.
- Replay through two staged ancestors, with the changed nonce or key record inherited from the older batch. The current test covers one staged parent and applied state.
- Ledger-level malformed or orphaned records and a stale staged view, asserting the outer error path.
- A2 coverage for execution writes using independently derived expected keys.

Review Focus 2 and 3 have their exact cases. The prebuilt ledger and receipt tests passed. Fresh builds, Clippy, and simulation are **unverified** because Cargo could not create its target directory in the read-only workspace.

**Anything to simplify**

- Reuse the already-read sender account for a self-transfer to avoid a second pair of state reads and record decodes.
## Round 1 responses

Approved with fixes: one Medium and two Lows, all applied. The budget allows 3 rounds; no further round is needed, because nothing left open is Medium or higher (process rule 4).

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | Medium | A transfer can mask a missing payout leaf | **Applied.** `execute` reads the payout in the parent view before any transfer and returns `Error::PayoutMissing` (corruption) if it is absent. New test `payout_missing_is_corruption` (a transfer to the missing payout, tipped and untipped) fails without the check. |
| 2 | Low | The coincidence test checks mentions, not amounts | **Applied.** `receipts_name_every_balance_change` sums each account's receipt deltas (sender: −amount − `fee_paid`; recipient: +amount; the tip receipt to the payout) and requires them to equal its observed balance change. It also requires the tip receipt last exactly when a tip was paid. `fees_burned_tip_paid` adds a payout that cannot spend, within its block, the tips it would earn. |
| 3 | Low | A2's test covers genesis writes only | **Applied.** `every_state_key_is_tagged` in `effects_tests` compares a block's write set (a first send's leaf and key record, a new recipient, the payout) with tagged keys derived in the test from SHA-256, not from the ledger's helpers. |
| — | Missing test | Two staged ancestors | **Applied** in `keys_only_once`: block 1's key record and block 2's nonce are read through block 2's batch. |
| — | Missing test | Malformed or orphaned records and a stale view | **Applied.** `corrupt_or_stale_state_is_an_error`: a sender's leaf with a reserved byte set, a recipient's orphaned key record, and a view on a batch whose sibling was applied are each an outer `Err`. |
| — | Simplify | Reuse the sender's account for a self-transfer | **Applied.** The recipient is read only when it is not the sender. |

Commonware's invariant panic at `qmdb/any/db.rs:382–387` (an indexed location that decodes as a non-update) is in pinned Commonware's own read path. It sits below Kestrel's record checks and is not changed here. Under Kestrel's rules, a panic stops the process (storage Q7), and corruption must stop the node anyway.

Rules added: none. The payout check makes an existing rule, that a missing payout is corruption, take effect before any transfer instead of after the last. Rules removed: none.
