# Spec: protocol formats

Status: draft (M1)
Owner approval: pending

## Purpose

The canonical bytes of what Kestrel signs, hashes, stores and sends beyond consensus's own messages: the transaction, the header, the block and the genesis. Each has exactly one encoding, and every decoder rejects any other, so two honest nodes never disagree about what a block or a transaction is.

## Scope

**Covers:** the transaction, the header, the block with its consensus context, the genesis, and their limits.

**Does not cover (owned elsewhere):**
- the composite signature, its context, message-hash IDs and addresses (crypto spec);
- votes, certificates and the coding commitment (consensus spec);
- the committee record, finalizations as served, receipts and proof frames (wallet-trust spec);
- what a transaction does, account records, fees and block validity (execution spec);
- the WAL, the archive and the configuration ID (storage spec);
- network frames and channels (network spec);
- transaction types other than transfer, which only have reserved numbers here (later milestones).

## Definitions

- **H(tag, x)**, **block digest**, **L**, **committee record**, **composite**: as in the wallet-trust spec.
- **Integers** are unsigned and big-endian, at fixed widths. There are no varints outside Commonware's own encodings.
- **BMT root**: Commonware's binary Merkle tree root, `H(leaf_count ‖ tree_root)` with position-hashed leaves; an empty list has the root of zero leaves.

## State and formats

### Transaction

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `version = 0x01` |
| 1 | 32 | `chain_id` |
| 33 | 2 | `tx_type` (table below) |
| 35 | 32 | `sender`: the sender's address hash (crypto spec, Addresses) |
| 67 | 8 | `nonce` |
| 75 | 32 | `recent`: the block digest of a recent block (execution spec V2) |
| 107 | 8 | `max_fee_per_byte` |
| 115 | 8 | `tip` |
| 123 | 1 | `keys_flag`: 0 no keys, 1 first-send keys follow |
| 124 | 0 or 1,378 | `keys`: `suite u16 = 0x0001 ‖ composite public key [1,344] ‖ recovery fingerprint [32]` |
| k | 4 | `payload_len`; must equal the type's payload size |
| k + 4 | payload_len | `payload` |
| m | 2 | `auth_suite = 0x0001` |
| m + 2 | 2,484 | `signature`: composite, role `tx`, over M |

**M**, the signed message, is every byte before `signature`. The transaction ID is the crypto spec's I1 over M, with role `tx`.

| `tx_type` | Name | Payload | M1 |
| --- | --- | --- | --- |
| `0x0000` | the tip receipt's type (execution spec); never a transaction | none | refused as a transaction |
| `0x0001` | transfer | `recipient [32] ‖ amount u64 ‖ reference u64` (48 bytes) | yes |
| `0x0002`–`0x0005` | delegate, undelegate, redelegate, withdraw | reserved | no (M3) |
| `0x0010`–`0x0012` | validator register, validator update, rotate consensus key (signer spec) | reserved | no (M3) |
| `0x0020`, `0x0021` | change keys, replace recovery key | reserved | no (M3) |
| `0x0100`–`0x01FF` | privacy, aggregated authorization, fee payer, multisig | reserved | no |

A transfer is 2,662 bytes, or 4,040 with first-send keys.

### Header

The HeaderV1 prefix (wallet-trust spec, 249 bytes), then:

| Offset | Size | Field |
| --- | --- | --- |
| 249 | 32 | `context_digest`: `H("KESTREL-CONTEXT", context bytes)`; zero in genesis |

`tx_root` is the BMT root over `H("KESTREL-TX-BYTES", transaction)` for each of the block's transactions, in block order, where `transaction` is its exact bytes, signature included. So one header digest names exactly one block body, even though two signatures of one M share an ID. M1's header is 281 bytes.

### Block

`header_len u16 ‖ header ‖ context_len u16 ‖ context ‖ tx_count u32 ‖ (tx_len u32 ‖ transaction) × tx_count`

- **The context** is Commonware's encoding of the `simplex::Context` the block was proposed under: the round, the leader's key and the parent's view and coding commitment. Coded certification reads it back through `CertifiableBlock::context` when a node never verified the block itself. Commonware requires the block digest to bind it, which it does through `context_digest`.
- **Who decodes it:** `kestrel-protocol` treats the context as opaque bytes of bounded length. `kestrel-consensus` decodes them with Commonware's codec and re-encodes them, and a block whose bytes differ is malformed. So the encoding is canonical, and the protocol crate needs no Commonware runtime or storage.
- **Genesis** carries no context bytes (`context_len = 0`). Its `CertifiableBlock::context` is the fixed value round (0, 0), the committee's first member as leader, and as parent view 0 with the commitment the simulation already builds: three zero digests and the coding configuration of one minimum and one extra shard (`kestrel_consensus::genesis::genesis_context`). Its own coding commitment is precomputed as the simulation does: the genesis digest twice, the hash of that context, and the same configuration (`kestrel_consensus::genesis::genesis_commitment`). Commonware never certifies genesis.
- **What the digest binds:** the block digest hashes the header alone. The transactions are bound through `tx_root`, the context through `context_digest`, and a block's exact bytes through Commonware's coding commitment.

### Genesis

| Field | Size |
| --- | --- |
| `version = 0x01` | 1 |
| `genesis_time_ms` | 8 |
| `epoch_length` L | 8 |
| `fee_per_byte`, `sig_fee`, `creation_fee` (execution spec F) | 8 each |
| committee record of epoch 0 (wallet-trust spec) | 19 + 1,354 × count |
| `payouts`: one address hash per member, in committee order | 32 × count |
| `account_count` | 4 |
| accounts, in strictly ascending order of address hash: `addr_hash [32] ‖ balance u64 ‖ keys_flag ‖ keys [0 or 1,378]` | 41 + 0 or 1,378 each |

`chain_id = H("KESTREL-CHAIN-ID", genesis body)`. M1 and M2 set L = 2⁶³, one epoch. The genesis header has height 0, epoch 0, `timestamp_ms = genesis_time_ms`, a zero parent, the empty BMT root for `tx_root` and `receipts_root`, the state root of the genesis accounts (execution spec), the history root of zero leaves, `next_committee = H("KESTREL-COMMITTEE", committee record)` and a zero `context_digest`.

### Limits

| Limit | Value |
| --- | --- |
| Block bytes, `BLOCK_MAX` | 1,048,576 |
| Transaction bytes, `TX_MAX` | 8,192 in M1. M3 raises it for the rotate-consensus-key transaction, whose payload alone is 9,245 bytes (signer spec) |
| Smallest transaction, `TX_MIN` | 2,662 (a transfer without keys) |
| Header bytes | 281 in M1; at most 1,024 (wallet-trust) |
| Context bytes | at most 1,536; Commonware's encoding is at most 1,474 (two varints, a 1,344-byte key, a varint and a 100-byte commitment) |
| Transactions per block, `MAX_TXS` | ⌊(`BLOCK_MAX` − 2 − 1,024 − 2 − 1,536 − 4) ÷ (`TX_MIN` + 4)⌋ = 392 |
| Genesis | committee of 4 to 127 members (consensus W1); at most 512 accounts, so its state changes fit G1's bound (storage spec, Limits) |

## Rules

P1. Every decoder accepts only the layouts above: a known version and type, `keys_flag` 0 or 1, a `payload_len` equal to the type's size, a known suite, and no trailing bytes. A context whose Commonware encoding does not reproduce its bytes is malformed (checked in `kestrel-consensus`). Anything else is malformed.
- Proved by: vectors `vectors/protocol-transaction.json`, `protocol-block.json` (each rejection); fuzz targets `protocol_transaction_decode`, `protocol_block_decode` (no panic; anything accepted re-encodes to itself).

P2. A length is checked against its limit before anything is allocated for it.
- Proved by: unit test `lengths_bounded_before_allocation` (a `tx_count` of 2³² − 1, a `tx_len` over `TX_MAX`, a `header_len` over 1,024, a `context_len` over 1,536 and an `account_count` over 512 are refused with no allocation).

P3. A transaction ID hashes M, never the signature: two valid signatures of one M give one ID.
- Proved by: unit test `tx_id_ignores_signature`; vector `vectors/protocol-transaction.json`.

P4. `tx_root` is the BMT root over each transaction's exact-bytes hash, in block order, `context_digest` hashes the context bytes, and the block digest is `H("KESTREL-BLOCK", header)`. Changing a transaction's signature bytes or the context changes the digest.
- Proved by: vector `vectors/protocol-block.json` (empty block, one transfer, `MAX_TXS` transfers); unit tests `context_changes_digest`, `signature_bytes_change_digest`.

P5. A genesis is canonical only with:
- accounts in strictly ascending address-hash order, whose balances sum within a u64;
- keys, where given, that hash to their account (crypto A1);
- a committee record of epoch 0 with `activation_height` 1, valid for consensus (W1);
- one payout per member;
- L = 2⁶³ in M1 and M2;
- a genesis block with no transactions.
- Proved by: vectors `vectors/protocol-genesis.json` (the body: a valid genesis with 512 accounts and its `chain_id`; one rejection per body item) and `crates/execution/vectors/protocol-genesis-full.json` (the same size of genesis, its `chain_id`, the genesis header the store creates, its coding commitment and a valid first child with one transfer; one rejection per P5 item, a committee W1 refuses and a genesis block with a transaction, under genesis's header and with its `tx_root` recomputed, included; the child's context names genesis's whole coding commitment), tested by `genesis_vector_matches`.

P6. `kestrel-protocol` holds the only copy of these encodings, of the HeaderV1 reader, of the receipt leaf and of state scheme 1. No other crate re-implements them. The crate depends on no `commonware-runtime`, and on no `std` feature of `commonware-storage`, whose BMT it uses.
- Proved by: review; CI check `protocol_has_no_storage` (`cargo tree -p kestrel-protocol`).

## Failure handling

A malformed transaction is refused where it arrives (network spec), and a block holding one is invalid (execution spec). A malformed header, block or genesis read back from the node's own storage is corruption and stops the node.

## Security argument

- **One meaning per byte string:** exact decoding and no trailing bytes (P1) mean two nodes cannot read one block differently.
- **Identity:** IDs hash the signed message only (P3), so a second valid signature encoding never creates a second transaction. `tx_root` hashes exact bytes (P4), so it never creates a second block under one header either.
- **Chain binding:** `chain_id` appears in M and in the signature context (crypto C1), so a transaction from another chain or reset never verifies.
- **Bounds:** every length is bounded before allocation (P2).

Assumption: SHA-256 is collision resistant.

## Test plan

Each rule names its proving tests.

## Notes for other specs

- **Storage:** the Limits row "Block contents" and O-S4 take `BLOCK_MAX`, `TX_MIN` and `MAX_TXS` from here: `MAX_RECEIPTS` = `MAX_TXS` + 1 = 393, counting the block's tip receipt (execution spec E4). The storage configuration ID changes with them, so M1's devnet starts from a fresh genesis.
- **Wallet-trust:** `tx_type` transfer is `0x0001`; the provisional receipt is adopted unchanged (execution spec E4).
- **Signer:** the rotate-consensus-key transaction is type `0x0012`.

## Open questions

- **O-P1, settled (owner, 2026-12-12):** change keys and replace recovery key are decided in M3, not before.

## Changelog

- 2026-12-12: first draft for M1 (decision 0033).
- 2026-12-12: revised after Codex's spec review (`prompts/reviews/m1-specs-codex-findings.md`).
- 2026-12-12: P6 allows `commonware-storage` without its `std` feature, for Commonware's BMT (owner, M1 PR 1 plan D-1).
