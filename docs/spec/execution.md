# Spec: execution

Status: draft (M1)
Owner approval: pending

## Purpose

The ledger: what an account holds, when a transaction is valid, what it changes, what it costs, and when a block is valid. Execution is a pure function of the parent state, the block and the chain's genesis parameters, so every honest node computes the same state root.

## Scope

**Covers:** account records (A), transfer validity (V) and effects (E), fees (F), block validity (BV) and block production (BP), for M1's single epoch.

**Does not cover (owned elsewhere):**
- byte layouts of transactions, headers, blocks and genesis (protocol spec);
- committing, publishing and recovering blocks and state (storage spec G, Q);
- pool admission and transaction relay (network spec);
- staking, epochs past 0, committee changes, rewards, slashing and account deletion (M3 and later);
- transaction types other than transfer (reserved in the protocol spec).

## Definitions

- **Account hash**: an address hash (crypto spec, Addresses).
- **Balance leaf**: the account's record under its account hash.
- **Key record**: the account's stored keys, under `H("KESTREL-KEYS", account hash)`.
- **Parameters**: `fee_per_byte`, `sig_fee`, `creation_fee`, the payouts and L, all from the genesis body (protocol spec). They change only with a new genesis.
- **Leader of a round**: the member Commonware's pinned elector chooses for the round (consensus spec O-C6).

## State and formats

### Balance leaf (32 bytes)

`version = 0x01 ‖ flags u8 ‖ 6 zero bytes ‖ balance u64 ‖ nonce u64 ‖ 8 zero bytes`

`flags` bit 0 means the key record is stored. Every other bit, and every reserved byte, is zero; anything else is corruption.

### Key record (1,379 bytes)

`version = 0x01 ‖ suite u16 = 0x0001 ‖ composite public key [1,344] ‖ recovery fingerprint [32]`

The key record is apart from the balance leaf so that balance proofs stay small (wallet-trust spec). Both are QMDB values under scheme 1 (storage spec Q1).

### Genesis state

Each genesis account becomes a balance leaf with nonce 0, plus its key record if its genesis entry carries keys. A payout absent from the accounts gets a balance leaf with balance 0.

### Receipt

The wallet-trust spec's provisional receipt, adopted unchanged: one per transaction, in block order, with `status = 0`. A block in which any tip was paid ends with one tip receipt:

`tx_id = H("KESTREL-TIPS", height u64)`, `status = 0`, `tx_type = 0x0000`, sender, nonce and fee zero, `recipient` = the proposer's payout, `amount` = the sum of the block's tips, `reference = 0`.

## Rules

### Accounts (A)

A1. Account records are decoded exactly. A malformed record, or a key record whose fingerprint and keys do not hash to its account, is corruption.
- Proved by: unit tests `balance_leaf_roundtrip`, `malformed_record_is_corruption`.

### Transfer validity (V)

A block is invalid if any of its transactions fails any of these checks. Each check runs on the state left by the transactions before it in the block.

V1. The transaction decodes (protocol P1), with this chain's `chain_id` and `tx_type` transfer.
- Proved by: unit test `refuses_other_chain_and_reserved_types`.

V2. `recent` is the digest of an ancestor of this block, genesis included, whose `timestamp_ms` is less than 600,000 ms before this block's.
- Proved by: unit tests `recent_window` (the edge at 599,999 and 600,000 ms), `recent_must_be_ancestor` (a sibling's digest is refused).

V3. The sender has a balance leaf, and `nonce` equals its nonce.
- Proved by: unit test `nonce_must_match`.

V4. With no stored key record, `keys_flag` is 1 and the keys hash to `sender` as a wallet account (crypto A1). With a stored key record, `keys_flag` is 0.
- Proved by: unit tests `first_send_keys_must_hash_to_sender`, `keys_only_once`.

V5. The signature verifies, both halves, under the stored or supplied keys and `ctx(tx, chain_id)`.
- Proved by: unit test `bad_signature_refused`; the crypto spec's vectors.

V6. `max_fee_per_byte` ≥ `fee_per_byte`, and `amount` + cost ≤ the sender's balance, where cost is F1's. All arithmetic is checked; an overflow makes the transaction invalid.
- Proved by: unit tests `fee_cap_below_rate_refused`, `cannot_overspend`, `overflow_refused`.

### Effects (E)

E1. The sender's balance falls by `amount` + cost, its nonce rises by one, and supplied keys become its key record.
- Proved by: unit test `transfer_effects`.

E2. The recipient's balance rises by `amount`. If it has no balance leaf, one is created with nonce 0 and no keys. A transfer to oneself changes only the fee and nonce.
- Proved by: unit tests `creates_recipient`, `self_transfer`.

E3. The byte fee, the signature fee and any creation fee are burned. The tip goes to the payout of the header's `proposer`.
- Proved by: unit test `fees_burned_tip_paid` (supply falls by exactly the burned amount).

E4. Every transaction yields its receipt, and a block with tips yields the tip receipt last, so every balance change names its account (wallet-trust H5).
- Proved by: unit test `receipts_name_every_balance_change`.

E5. A block's changes are the final value of every key it touched, each once (storage spec Q2).
- Proved by: unit test `changes_are_final_values`.

### Fees (F)

F1. cost = `tx_len` × `fee_per_byte` + `sig_fee` + `tip`, plus `creation_fee` when the recipient has no balance leaf.
- Proved by: unit test `cost_formula`.

F2. The parameters come from genesis (proposed values: O-E1). The rate is fixed, and `max_fee_per_byte` exists so that an adjusting base fee can switch on by upgrade.
- Proved by: vector `vectors/protocol-genesis.json`.

### Block validity (BV)

BV1. A block is valid only if:
- its header has version 1, this chain's `chain_id`, height one above its parent's, epoch ⌊height / L⌋, a `timestamp_ms` greater than its parent's, the parent's digest and a zero `next_committee`;
- `proposer` names the leader of the block's round;
- it holds at most `MAX_TXS` transactions and `BLOCK_MAX` bytes;
- every transaction is valid (V);
- `tx_root`, `receipts_root`, `state_root` and `history_root` equal what executing it gives.
- Proved by: unit tests `block_validity` (one refusal per item); sim scenario `m1_transfers_finalize`.

BV2. During live voting, a voter also refuses a proposal whose `timestamp_ms` is more than 1 s ahead of or 10 s behind its own clock. Replay and catch-up never read the clock.
- Proved by: unit test `proposal_time_window`; sim scenario `m1_catch_up` (a node replays day-old blocks).

BV3. Executing a block is `Store::certify` (storage spec G1). A finalized block that fails execution stops the node.
- Proved by: unit test `finalized_invalid_block_stops`.

### Block production (BP)

BP1. The leader builds on the parent Commonware gives it, with `timestamp_ms` = the larger of the parent's + 1 and its clock.
- Proved by: unit test `proposal_timestamp`.

BP2. It takes transactions from its pool by tip per byte, highest first, then by arrival. It keeps each sender's nonces consecutive, skips any transaction that fails V on the running state, and stops at `MAX_TXS` or `BLOCK_MAX`. An empty block is valid.
- Proved by: unit test `builds_valid_blocks` (every built block passes BV1); sim scenario `m1_transfers_finalize`.

### Determinism (D)

D1. Execution uses no floating point, no clock and no hash-map iteration order. A block executed twice, or on two nodes, gives the same bytes.
- Proved by: unit test `execution_is_deterministic` (replays a 1,000-block chain twice and compares every root); sim scenario `m1_transfers_finalize` (all validators publish the same roots).

## Failure handling

| Event | Behaviour |
| --- | --- |
| Proposal fails BV1 or BV2 | Not certified; the voter times out the view, as for any invalid proposal |
| Finalized block fails execution | Corruption: the node stops (BV3) |
| Malformed account record | Corruption: the node stops (A1) |
| Arithmetic overflow | The transaction is invalid (V6) |

## Security argument

- **No replay:** the nonce rises with every included transaction (E1), and V2 bounds a transaction's life to 10 minutes, so a signed transaction is included at most once and never after its window.
- **Only the owner spends:** V4 and V5 tie a spend to the keys that hash to the address, and the keys can be stored only once.
- **Supply:** E3 burns fees and moves tips, and every change appears in a receipt (E4), so supply changes only by burned fees.
- **Determinism:** D1 and the storage spec's commit rules give every node the same roots, so certificates finalize one state.

Assumptions: the crypto spec's composite signature is unforgeable, and SHA-256 is collision resistant.

## Test plan

| Rules | Tests |
| --- | --- |
| A1 | `balance_leaf_roundtrip`, `malformed_record_is_corruption` |
| V1–V6 | the unit tests named under each rule |
| E1–E5, F1, F2 | the unit tests named under each rule; `vectors/protocol-genesis.json` |
| BV1–BV3, BP1, BP2 | the unit tests named; sim `m1_transfers_finalize`, `m1_catch_up` |
| D1 | `execution_is_deterministic`; sim `m1_transfers_finalize` |

## Notes for other specs

- **Storage:** the WAL entry becomes `(kind, block bytes, changes, receipts)`, replacing O-S4's header-only form, and the balance leaf and key record replace S4's provisional records. Both change the configuration ID.
- **Wallet-trust:** a balance proof proves the balance leaf; the tip receipt has `tx_type` `0x0000`.

## Open questions

- **O-E1 (owner, economics):** proposed values: 1 KSTL = 10⁹ base units; `fee_per_byte` = 1,000; `sig_fee` = 100,000; `creation_fee` = 30,000,000, about 10 transfers' fees. A plain transfer then costs 2,762,000 base units, about 0.0028 KSTL.
- **O-E2 (owner):** which milestone deletes accounts that have been empty for a day (design, Account lifecycle). M1 never deletes.

## Changelog

- 2026-12-12: first draft for M1 (decision 0033).
