# kestrel-wallet

Owns light-client verification, wallet keys and payment requests.

**Spec:** `docs/spec/wallet-trust.md` (S1, H1, B1 so far); `docs/spec/storage.md` (Q5's absence forms).

## Public interface

`proof` (wallet-trust State proof, Receipt proof):
- `StateProof { account, qmdb_root, body: Body::Present { value, proof } | Body::Absent(proof) }`. `decode` reads the wallet-trust layout exactly, within B1 (a 16,384-byte body, 122 MMR digests, values of 1–4,096 bytes). `encode` refuses whatever `decode` would refuse, in both body variants (embedded branch counts and values included). `verify(state_root, account)` is S1: the account's value, or `None` for a proved absence.
- `ReceiptProof { receipt, index, branch, header, anchor: Anchor::Itself | Anchor::History { anchor_digest, mmr_leaves, digests } }`. `decode` is exact within B1 (8,192 bytes, 32 BMT siblings, a HeaderV1 of 249–1,024 bytes checked before it is read, 122 MMR digests) and refuses a receipt whose version is not 0x01; `encode` likewise. `verify(anchor, height, index)` is H1 against a header the wallet accepted, for the block and receipt index the wallet asked about, giving `Verified { receipt, index, height, block }`; a valid proof for another block or another receipt is refused (wallet-trust, Proof request and reply).
- `Error`: `TooLarge`, `Malformed`, `Scheme`, `Account`, `StateRoot`, `Anchor`, `Proof`, `Block`.

Vectors: `vectors/state-proof-*.json` (S1: present, absent between neighbours, absent beside the only key, absent in an empty database, wrong scheme, wrong root, wrong key, tampered value) and `vectors/receipt-proof-*.json` (H1, each with the height asked for: kind 0, kind 1, another block than asked, wrong index, tampered receipt, wrong anchor, kind-1 `mmr_leaves` not the anchor's height, tampered MMR branch). They are generated from `kestrel-execution`'s own stores; `regenerate_vectors` rewrites them, only with a spec change.

## Invariants

- The wallet verifies everything itself from a pinned checkpoint; it trusts no server.
- Every decoder checks its B1 bound before reading, reads exactly and refuses trailing bytes. No input panics a decoder or a verifier.
- A state proof verifies only for the account asked for, and only if scheme 1 binds its QMDB root to the header's `state_root`.
- A receipt proof verifies only for the block asked for. A kind-0 proof verifies only when its header is the accepted anchor; a kind-1 proof only through the anchor's history root at exactly the anchor's height, for a header below it.
- The HeaderV1 reader, the receipt leaf and scheme 1 are `kestrel-execution`'s, the single copy, until the protocol spec owns the header.
- Wallet keys are encrypted at rest, and the recovery words are never written to logs, history or crash reports.
