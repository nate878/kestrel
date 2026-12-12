# Spec: execution

Status: draft (M1)
Owner approval: pending

## Purpose

The ledger: what an account holds, when a transaction is valid, what it changes, what it costs, and when a block is valid. Execution is a pure function of the parent state, the block and the chain's genesis parameters, so every honest node computes the same state root.

## Scope

**Covers:** account records (A), transfer validity (V) and effects (E), fees (F), block validity (BV), the application Commonware calls (AP) and block production (BP), for M1's single epoch.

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
- **Context**: the block's embedded Commonware context (protocol spec, Block).
- **Payout of a block**: the genesis payout of the committee member whose key is the context's leader.

## State and formats

### Balance leaf (32 bytes)

`version = 0x01 ‖ flags u8 ‖ 6 zero bytes ‖ balance u64 ‖ nonce u64 ‖ 8 zero bytes`

`flags` bit 0 means the key record is stored, and a key record exists exactly when it is set. Every other bit, and every reserved byte, is zero. Anything else is corruption.

### Key record (1,379 bytes)

`version = 0x01 ‖ suite u16 = 0x0001 ‖ composite public key [1,344] ‖ recovery fingerprint [32]`

The key record is apart from the balance leaf so that balance proofs stay small (wallet-trust spec). Both are QMDB values under scheme 1 (storage spec Q1).

### Genesis state

Each genesis account becomes a balance leaf with nonce 0, plus its key record if its genesis entry carries keys. A payout absent from the accounts gets a balance leaf with balance 0.

### Receipt

The wallet-trust spec's provisional receipt, adopted unchanged: one per transaction, in block order, with `status = 0`. `fee_paid` is the transaction's whole cost (F1), tip and creation fee included. A block in which any tip was paid ends with one tip receipt:

`tx_id = H("KESTREL-TIPS", height u64)`, `status = 0`, `tx_type = 0x0000`, a zero sender (none), nonce and fee zero, `recipient` = the block's payout, `amount` = the sum of the block's tips, `reference = 0`.

## Rules

### Accounts (A)

A1. Account records are decoded exactly. A malformed record, a flag that disagrees with the key record's presence, or a key record whose keys do not hash to its account is corruption.
- Proved by: unit tests `balance_leaf_roundtrip`, `malformed_record_is_corruption` (one case each).

### Transfer validity (V)

A block is invalid if any of its transactions fails any of these checks. Each check runs on the state left by the transactions before it in the block.

V1. The transaction decodes (protocol P1), with this chain's `chain_id` and `tx_type` transfer.
- Proved by: unit test `refuses_other_chain_and_reserved_types`.

V2. `recent` is the digest of an ancestor of this block, genesis included, whose `timestamp_ms` is less than 600,000 ms before this block's. It depends only on the block's own ancestry, never on what the node has finalized, pruned or synced. BV1's 50 ms spacing bounds the candidates to 12,000.
- Proved by: unit tests `recent_window` (the edges at 599,999 and 600,000 ms) and `recent_must_be_ancestor` (a sibling's digest is refused); sim scenario `m1_catch_up` (the same verdicts on a fork, after a restart and after a state sync).
- **Why an ancestor, not a finalized block:** the design names a recent finalized block. Validity cannot depend on each node's knowledge of finality, and once a block is finalized, so is every ancestor. So every finalized block's references are finalized blocks, as the design intends.
- **Lookup:** the node keeps (digest, height, `timestamp_ms`) for the committed blocks of the last 10 minutes and for the certified blocks in its WAL, and walks parent links from the block's parent. At restart it rebuilds them from the retained archive and the WAL. M1's retention keeps the last hour (wallet-trust RT0; decision 0033), so the archive always covers the window, and a synced node backfills the same headers (storage Y3).

V3. The sender has a balance leaf, `nonce` equals its nonce, and that nonce is below 2⁶⁴ − 1.
- Proved by: unit tests `nonce_must_match`, `nonce_overflow_refused`, `no_double_spend_across_blocks` (the same transaction in a later block is refused).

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

E3. The byte fee, the signature fee and any creation fee are burned. The block's tips are summed and credited once to the block's payout, after its last transaction, with checked arithmetic.
- Proved by: unit test `fees_burned_tip_paid` (supply falls by exactly the burned amount).

E4. Every transaction yields its receipt, and a block with tips yields the tip receipt last, so every balance change names its account as sender or recipient (wallet-trust H5).
- Proved by: unit test `receipts_name_every_balance_change`, including the cases where sender, recipient and payout coincide.

E5. A block's changes are the final value of every key it touched, each once (storage spec Q2).
- Proved by: unit test `changes_are_final_values`.

### Fees (F)

F1. cost = `tx_len` × `fee_per_byte` + `sig_fee` + `tip`, plus `creation_fee` when the recipient has no balance leaf.
- Proved by: unit test `cost_formula`.

F2. The parameters come from genesis (proposed values: O-E1). The rate is fixed, and `max_fee_per_byte` exists so that an adjusting base fee can switch on by upgrade.
- Proved by: vector `vectors/protocol-genesis.json`.

### Block validity (BV)

BV1. A block is valid only if:
- its header has version 1, this chain's `chain_id`, height one above its parent's, epoch ⌊height / L⌋, a `timestamp_ms` at least 50 ms after its parent's, the parent's digest and a zero `next_committee`;
- its context's round is in this epoch, its leader is the pinned elector's leader for that round and a committee member, and its parent commitment names the header's parent;
- it holds at most `MAX_TXS` transactions and `BLOCK_MAX` bytes;
- every transaction is valid (V);
- `tx_root`, `receipts_root`, `state_root` and `history_root` equal what executing it gives.
- Proved by: unit tests `block_validity` (one refusal per item); sim scenario `m1_transfers_finalize`.

BV2. When Commonware asks the application to verify a block, it also refuses a `timestamp_ms` more than 1 s ahead of or 10 s behind the runtime's clock (CW `Clock`, simulated under the deterministic runtime). `Store::certify`, restart replay (G4) and finalized delivery (G5) never read a clock.
- Proved by: unit test `proposal_time_window`; sim scenario `m1_catch_up` (a node catches up through day-old finalized blocks).

BV3. A finalized block that fails execution stops the node.
- Proved by: unit test `finalized_invalid_block_stops`.

### The application (AP)

The application is what Commonware's coded marshal calls (CW `marshal/coding/marshaled.rs`).

AP1. `propose(context)` builds on the parent the context names (BP), embeds the context, and writes nothing durable. Dropping its future discards the block.
- Proved by: unit test `propose_is_cancellation_safe`.

AP2. `verify(context, block)` answers true only if the embedded context equals the context Commonware passes, BV1 and BV2 hold, and `Store::certify` (storage G1) has executed the block, checked its roots and synced it to the WAL. This holds on both paths: live verification, and certification from the embedded context when the node never verified the block itself. So every finalize vote rests on G1 (consensus B3).
- Proved by: sim scenario `m1_certify_after_wal_sync`. The harness's B3 check runs at every finalize release, on the embedded-context path, with a WAL sync that fails, and with a crash before commit or acknowledgement.

AP3. Finalized blocks reach `Store::finalize` through marshal, and at restart through `Store::open` (storage G4, G5). Neither re-runs BV2.
- Proved by: sim scenario `m1_catch_up`.

AP4. If the runtime's clock moves backward, or forward more than 1 s beyond the monotonic clock's advance, the application refuses every `verify` and proposes nothing. It resumes once a finalized block's `timestamp_ms` is within BV2's window of its clock (design, Transaction format).
- Proved by: unit test `clock_jump_abstains`.

### Block production (BP)

BP1. The leader builds on the parent Commonware gives it. It waits until its clock reaches the parent's `timestamp_ms` + 50, then uses its clock as `timestamp_ms`. The design's 250 ms block time never waits.
- Proved by: unit test `proposal_timestamp`.

BP2. It takes transactions from its pool by tip per byte, highest first, then by arrival. It keeps each sender's nonces consecutive, skips any transaction that fails V on the running state, and stops at `MAX_TXS` or `BLOCK_MAX`. An empty block is valid.
- Proved by: unit test `builds_valid_blocks` (every built block passes BV1); sim scenario `m1_transfers_finalize`.

### Determinism (D)

D1. Execution uses no floating point, no clock and no hash-map iteration order. A block executed twice, or on two nodes, gives the same bytes.
- Proved by: unit test `execution_is_deterministic` (replays a 1,000-block chain twice and compares every root); sim scenario `m1_transfers_finalize` (all validators publish the same roots).

## Failure handling

| Event | Behaviour |
| --- | --- |
| Proposal fails BV1 or BV2, or `Store::certify` refuses it | `verify` answers false; the voter times out the view, as for any invalid proposal |
| WAL sync fails during `Store::certify` | `verify` answers false and the storage error stops the node (storage spec, Failure handling) |
| Clock jump | The node abstains until its clock agrees with finality again (AP4) |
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

Each rule names its proving tests.

## Notes for other specs

- **Storage:** a kind-0 WAL entry (a block certified through G1) becomes `(kind, block bytes, changes, receipts)`, replacing O-S4's header-only form. A kind-1 entry (Y5's synced boundary) keeps its header-only form. The balance leaf and key record replace S4's provisional records. Both changes alter the configuration ID.
- **Wallet-trust:** a balance proof proves the balance leaf; the tip receipt has `tx_type` `0x0000`.

## Open questions

- **O-E1 (owner, economics):** proposed values: 1 KSTL = 10⁹ base units; `fee_per_byte` = 1,000; `sig_fee` = 100,000; `creation_fee` = 30,000,000, about 10 transfers' fees. A plain transfer then costs 2,762,000 base units, about 0.0028 KSTL.
- **O-E2 (owner):** which milestone deletes accounts that have been empty for a day (design, Account lifecycle). M1 never deletes.

## Changelog

- 2026-12-12: first draft for M1 (decision 0033).
- 2026-12-12: after Codex's spec review:
  - the application contract (AP): verification gated on G1 on both paths, clock reads confined to verification, and clock-jump abstention;
  - V2 independent of local finality, bounded through a 50 ms minimum block spacing (BV1, BP1);
  - the leader and payout come from the embedded context;
  - tips are credited once at the block's end, and `fee_paid` is the whole cost;
  - record consistency and nonce overflow are explicit.
