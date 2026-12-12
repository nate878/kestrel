# kestrel-protocol

Owns the transaction, block header, certificate and handoff formats, and their canonical encodings.

**Spec:** `docs/spec/protocol.md` (P1–P6), with `docs/spec/wallet-trust.md` (HeaderV1, Receipt, State proof) and `docs/spec/storage.md` (R1–R2).

## Public interface

`header` (wallet-trust, HeaderV1):
- `Header::decode(bytes)` reads the HeaderV1 prefix: `height`, `parent`, `receipts_root`, `state_root`, `history_root`, `next_committee` and the block `digest`. It refuses a length outside `HEADER_PREFIX` (249) ..= `HEADER_MAX` (1,024) bytes or a version other than `HEADER_VERSION` (`HeaderError`).
- `block_digest(header)` is `H("KESTREL-BLOCK", header bytes)`.

`receipts` (storage spec R1–R2):
- `leaf(receipt)` is `H("KESTREL-RECEIPT", receipt)`; `root(receipts)` is the header's `receipts_root`, Commonware's BMT over the leaves; `proof(receipts, index)` rebuilds the tree from the stored receipts. The caller bounds the receipt count.

`tx` (protocol P1–P3):
- `Transaction::decode(bytes)` accepts exactly the transfer layout: version 1, `tx_type` transfer, `keys_flag` 0 or 1, suite `0x0001` for the keys and `auth_suite`, `payload_len` 48 and no trailing bytes. It refuses an input over `TX_MAX` (8,192) on its length first and allocates nothing (`TxError` names the rule and the offset). Signature, keys and chain checks are execution's (V1–V6).
- `encode()` gives the exact bytes back (2,662, or 4,040 with first-send keys); `message()` is M, every byte before `signature`; `id()` is crypto I1 over M with role `tx`, so it ignores the signature (P3).

`state` (wallet-trust, State proof):
- `scheme1(r)` is `H("KESTREL-STATE", 0x0001 ‖ r)`, the header's `state_root` for canonical root r; `SCHEME_1` is its number.

## Vectors

- `vectors/receipts-root.json`: receipt roots over 0, 1, 2, 3 and 1,000 receipts (R1).
- `vectors/protocol-transaction.json`: a transfer with and without first-send keys, each with its ID and the public key its signature verifies under; the same transfer with a second valid signature (other bytes, the same ID, P3); and one rejection per P1 rule and for `TX_MAX` (P2), with the decoder's error. Signatures are hedged, so regenerating changes their bytes but not the IDs.

Regenerated only with a spec change (`cargo nextest run -p kestrel-protocol --run-ignored only regenerate_vectors`).

Fuzz target: `protocol_transaction_decode` (no panic; anything accepted re-encodes to itself).

## Invariants

- This crate is the only copy of its encodings, the HeaderV1 reader, the receipt leaf and state scheme 1 (P6).
- It depends on no `commonware-runtime`, and on `commonware-storage` only without `std`, for the BMT (P6; CI `protocol_has_no_storage`).
- Each value has exactly one encoding; every non-canonical encoding is rejected.
- Decoding network input never allocates without a bound.
- Every wire format has a fuzz target in `fuzz/` and published test vectors.
