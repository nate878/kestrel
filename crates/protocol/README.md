# kestrel-protocol

Owns the transaction, block header, certificate and handoff formats, and their canonical encodings.

**Spec:** `docs/spec/protocol.md` (P1–P6), with `docs/spec/wallet-trust.md` (HeaderV1, Receipt, State proof) and `docs/spec/storage.md` (R1–R2).

## Public interface

`header` (wallet-trust, HeaderV1):
- `Header::decode(bytes)` reads the HeaderV1 prefix: `height`, `timestamp_ms`, `parent`, `tx_root`, `receipts_root`, `state_root`, `history_root`, `next_committee` and the block `digest`. It refuses a length outside `HEADER_PREFIX` (249) ..= `HEADER_MAX` (1,024) bytes or a version other than `HEADER_VERSION` (`HeaderError`).
- `block_digest(header)` is `H("KESTREL-BLOCK", header bytes)`.
- `HeaderM1` is M1's whole header (protocol spec, Header): every HeaderV1 field, then `context_digest`, `HEADER_M1` (281) bytes. `decode` accepts exactly 281 bytes with version 1; `encode` and `digest` give the bytes and the block digest. Field values are execution's to check (BV1).

`block` (protocol P1, P2, P4):
- `Block::decode(bytes)` reads `header_len ‖ header ‖ context_len ‖ context ‖ tx_count ‖ (tx_len ‖ transaction) × tx_count`. It refuses a block over `BLOCK_MAX` (1,048,576), a `header_len` other than 281, a `context_len` over `CONTEXT_MAX` (1,536), a `tx_count` over `MAX_TXS` (392), a `tx_len` over `TX_MAX`, a transaction whose own length is not its `tx_len`, and trailing bytes (`BlockError`). Each length is checked before anything is allocated for it; the transaction list grows only as transactions decode.
- `Block::read_header(bytes)` reads only the bound, `header_len` and the header, with `decode`'s checks and errors for them, so a block's height is known before its body is read (storage G5).
- `encode()` gives the exact bytes back, and refuses a block over the same limits; `digest()` is the header's block digest.
- The context is opaque here: `kestrel_consensus::context::canonical_context` checks it. Whether the header's roots and `context_digest` match the body is execution's (BV1).
- `tx_root(txs)` is Commonware's BMT over `H("KESTREL-TX-BYTES", transaction)` for each transaction's exact bytes; `context_digest(context)` is `H("KESTREL-CONTEXT", context)`.

`receipts` (storage spec R1–R2):
- `Fields { tx_id, status, tx_type, sender, sender_nonce, fee_paid, recipient, amount, reference }::encode()` is the 132-byte receipt at the wallet-trust table's offsets (`fields_at_their_offsets`).
- `leaf(receipt)` is `H("KESTREL-RECEIPT", receipt)`; `root(receipts)` is the header's `receipts_root`, Commonware's BMT over the leaves; `proof(receipts, index)` rebuilds the tree from the stored receipts. The caller bounds the receipt count.

`tx` (protocol P1–P3):
- `Transaction::decode(bytes)` accepts exactly the transfer layout: version 1, `tx_type` transfer, `keys_flag` 0 or 1, suite `0x0001` for the keys and `auth_suite`, `payload_len` 48 and no trailing bytes. It refuses an input over `TX_MAX` (8,192) on its length first and allocates nothing (`TxError` names the rule and the offset). Signature, keys and chain checks are execution's (V1–V6).
- `encode()` gives the exact bytes back (2,662, or 4,040 with first-send keys); `message()` is M, every byte before `signature`; `id()` is crypto I1 over M with role `tx`, so it ignores the signature (P3).

`genesis` (protocol P5's body items, P2):
- `Genesis::decode(bytes)` reads the genesis body and checks its layout and P5's body items, each refused with a `GenesisError` naming the account where one applies:
  - version 1 and L = 2⁶³ (`EPOCH_LENGTH_M1`);
  - epoch 0's committee record with `activation_height` 1 and 4 to 127 members, and one payout per member;
  - at most 512 accounts (`ACCOUNTS_MAX`), checked before anything is allocated;
  - accounts in strictly ascending address order, with balances summing within a u64;
  - keys, where given, with suite `0x0001`, a valid composite key and the account's own A1 address.
- The record's members are consensus's to check (W1, in `kestrel-execution`'s `genesis::admit`). `members()` reads them as `RecordMember { suite, public_key, weight }`, rechecking the record's head and that its declared count fills it exactly, so a hand-built `Genesis` is refused too.
- `encode()` gives the bytes back. `chain_id(body)` is `H("KESTREL-CHAIN-ID", body)`, and `committee_hash(record)` is `H("KESTREL-COMMITTEE", record)`, the genesis header's `next_committee`.

`state` (wallet-trust, State proof; execution spec A2):
- `scheme1(r)` is `H("KESTREL-STATE", 0x0001 ‖ r)`, the header's `state_root` for canonical root r; `SCHEME_1` is its number.
- `Record` is every kind of state record. `Record::ALL` lists each kind, `tag()` gives its own tag (`KESTREL-BALANCE`, `KESTREL-KEYS`), and `key(account hash)` is `H(tag, account hash)`. Every state key comes from it; none is raw. The tags are distinct and prefix-free (`state_tags_are_unique`).

## Vectors

- `vectors/receipts-root.json`: receipt roots over 0, 1, 2, 3 and 1,000 receipts (R1).
- `vectors/protocol-transaction.json`: a transfer with and without first-send keys, each with its ID and the public key its signature verifies under; the same transfer with a second valid signature (other bytes, the same ID, P3); and one rejection per P1 rule and for `TX_MAX` (P2), with the decoder's error. Signatures are hedged, so regenerating changes their bytes but not the IDs.

- `vectors/protocol-block.json`: an empty block and a one-transfer block, each with its digest, `tx_root` and `context_digest`; a `MAX_TXS` block rebuilt from the one-transfer block (its length, SHA-256 and digest); and one rejection per P1 and P2 rule, with the decoder's error. Its context is 100 opaque bytes.

- `vectors/protocol-genesis.json`: a valid body with 4 members and 512 accounts (two with keys) and its `chain_id`, then one rejection per P5 body item, each as edits to a small valid body, with the decoder's error.

Regenerated only with a spec change (`cargo nextest run -p kestrel-protocol --run-ignored only regenerate_vectors`).

Fuzz targets: `protocol_transaction_decode`, `protocol_block_decode` and `protocol_genesis_decode` (no panic; anything accepted re-encodes to itself).

## Invariants

- This crate is the only copy of its encodings, the HeaderV1 reader, the receipt leaf and state scheme 1 (P6).
- It depends on no `commonware-runtime`, and on `commonware-storage` only without `std`, for the BMT (P6; CI `protocol_has_no_storage`).
- Each value has exactly one encoding; every non-canonical encoding is rejected.
- Decoding network input never allocates without a bound.
- Every wire format has a fuzz target in `fuzz/` and published test vectors.
