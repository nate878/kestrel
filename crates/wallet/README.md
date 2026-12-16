# kestrel-wallet

Owns light-client verification, wallet keys and payment requests.

**Spec:** `docs/spec/wallet-trust.md` (E1, E2, E4 under the genesis committee, S1, H1, B1, B2, W1–W3, X1, X1a–X1e, and Proof request and reply so far); `docs/spec/storage.md` (Q5's absence forms).

## Public interface

`proof` (wallet-trust State proof, Receipt proof):
- `StateProof { account, qmdb_root, body: Body::Present { value, proof } | Body::Absent(proof) }`. `decode` reads the wallet-trust layout exactly, within B1 (a 16,384-byte body, 122 MMR digests, values of 1–4,096 bytes). `encode` refuses whatever `decode` would refuse, in both body variants (embedded branch counts and values included). `verify(state_root, account)` is S1: the account's balance leaf, proved under its tagged key `H("KESTREL-BALANCE", account)` (execution spec A2), or `None` for a proved absence.
- `ReceiptProof { receipt, index, branch, header, anchor: Anchor::Itself | Anchor::History { anchor_digest, mmr_leaves, digests } }`. `decode` is exact within B1 (8,192 bytes, 32 BMT siblings, a HeaderV1 of 249–1,024 bytes checked before it is read, 122 MMR digests) and refuses a receipt whose version is not 0x01; `encode` likewise. `verify(anchor, height, index)` is H1 against a header the wallet accepted, for the block and receipt index the wallet asked about, giving `Verified { receipt, index, height, block }`; a valid proof for another block or another receipt is refused (wallet-trust, Proof request and reply).
- `Error`: `TooLarge`, `Malformed`, `Scheme`, `Account`, `StateRoot`, `Anchor`, `Proof`, `Block`.

Vectors: `vectors/state-proof-*.json` (S1: present, absent between neighbours, absent beside the only key, absent in an empty database, wrong scheme, wrong root, wrong key, tampered value) and `vectors/receipt-proof-*.json` (H1, each with the height asked for: kind 0, kind 1, another block than asked, wrong index, tampered receipt, wrong anchor, kind-1 `mmr_leaves` not the anchor's height, tampered MMR branch). They are generated from `kestrel-execution`'s own stores; `regenerate_vectors` rewrites them, only with a spec change.

`frame` (wallet-trust, Proof request and reply), shared with the node:
- `Request { id, held, query: Query::State { account } | Query::Receipt { height, index } }`. `encode` gives exactly 70 or 50 bytes. `decode` gives `RequestError::Dropped` for a frame with no `id` to answer (shorter than 5 bytes, or another version), and `RequestError::Invalid { id }` for any other malformed frame.
- `Reply { id, status: Status::Proof { proof, bundle } | Invalid | Expired | Busy }`, with `Bundle { header, committee, finalization }`. `decode(frame, kind)` checks the whole frame against `REPLY_MAX` (524,288 bytes) first, then each length field against its bound (the proof by the kind asked for, a 249–1,024-byte header, `COMMITTEE_RECORD_MAX`, `FINALIZATION_MAX`) before reading its bytes. `encode` refuses the same. `REPLY_LARGEST` (505,102) is the derivation for 127 members and the largest proof.
- `Outstanding<P>` holds a command's requests by peer and `id`. `send` refuses a reused `id`. `receive(peer, frame)` drops a frame over the cap, for another peer, for an unknown `id`, a duplicate or a late one (`expire`). Otherwise it retires the request and returns the `Answer` or a `Reject`: the proof must be of the kind asked, for the account, or the block and receipt index, asked. An omitted bundle is taken only for a request that named an anchor, as `AnchorRef::Held(digest)`; the caller verifies against it only while it is still its accepted, usable anchor. A sent bundle is `AnchorRef::Sent`, to go through E4.

Frame vectors: `vectors/proof-frames.json` (each request kind; the dropped and `invalid` requests of P2; each status; a bundle present and omitted; a terminal anchor with its committee record; a reply one byte over the cap). `regenerate_frame_vectors` rewrites it, only with a spec change.

`anchor` (wallet-trust E1, E2, E4; M2's one epoch, L = 2⁶³; X1a):
- `Pins::new(genesis_body, genesis_header)`: the only trust root. Its `chain_id` and committee come from the body (P5, W1); the header must be the body's genesis header in every field the body fixes (chain, height and epoch 0, time, zero parent and context, the empty transaction, receipt and history roots, the committee record's hash). Its state root comes from the genesis state, which the caller derives with a store (protocol P5).
- `Anchor::genesis(&pins)`; `Anchor::accept(&pins, header, finalization) -> Result<Option<Anchor>, Reject>`: E1 (the pinned chain first, so another chain is `OtherChain`), then lower heights refused (`Lower`), the anchor itself a no-op (`None`), then E2 (`kestrel_consensus::finalization::verify_finalization`, epoch 0, the header's block), then a verified second digest at the anchor's height is `Alarm` (C5), a time not above the anchor's is `Lower`, and a terminal header is `Terminal` (M3).

`store` (wallet-trust W1–W3, X1, X1c, X1d):
- `WalletStore::open(context, &pins) -> (WalletStore, Opened::{Fresh, Resumed, Reset})`: CW `Metadata` partition `wallet-trust` (key 2, the chain state; key 3, the object index; never key 1, the network state, which a devnet wallet does not have; any other key is corruption) and a CW contiguous variable journal `wallet-objects`, object i at position i. The journal opens with `init_at_most(count)`, so objects never committed are discarded. Another chain's state is replaced by this chain's genesis state with an empty index, committed before `open` returns (X1d). The context's storage directory must exist before the runtime starts (CW syncs it then).
- `commit(self, Change { anchor, balance, objects }) -> Result<Self, _>`: W2's order (append, journal sync, then the Metadata sync, the commit point). A failed or cancelled commit consumes the store. `objects(kind)` reads each committed object and checks its digest.
- Recovery (W3): both Metadata copies invalid (CW's check), fewer objects than the index counts, an object damaged or not matching its digest, a value that does not decode, or a stored anchor bundle that E4 refuses from the genesis anchor is `Error::Corrupt`, naming it.

`keys` (wallet-trust W4; crypto K5; decision 0054 D-5): `Keys::create(context, passphrase, &spending, Option<&recovery>) -> Address` seals both seeds in CW `Metadata` partition `wallet-keys` with one sync, refusing an existing wallet; `Keys::open(context, passphrase)` (`NoWallet`, `WrongPassphrase`, `Corrupt`); `Keys::exists`; `address()` and `spending_key()` for the one account, index 0 on the testnet. `PASSPHRASE_ITERATIONS` = 210,000, the owner's floor. `Keys` formats as `[redacted]`.

`budget` (wallet-trust B2, P1): `Budget::charge(bytes, composite)`, `request_timeout(now_ms)` (10 s per request within 60 s per command), `Exceeded`'s text is B2's; `first_verified(nodes, attempt)` tries at most 8 nodes, each once, and stops at once when a budget runs out.

`tx` (execution spec, Transactions): `Transfer { sender, nonce, recent, keys, to, amount, tip }`, the one transfer builder the sim's load, the devnet's load client and `send` share. `unsigned(params)` fills the chain ID and the fee cap (the chain's fee per byte), with the reference equal to the nonce; `sign(key, params)` signs it under role `tx`, hedged with the system's randomness (the sim signs `unsigned` with its seeded randomness instead).

## Invariants

- The wallet verifies everything itself from its pins (the genesis, on the devnet); it trusts no node or server.
- An alarm needs a quorum's verified finalization: no node raises it alone.
- Nothing a change holds is shown before its Metadata sync (W2); a stored chain other than the pinned one is never shown (X1d).
- Every decoder checks its B1 bound before reading, reads exactly and refuses trailing bytes. No input panics a decoder or a verifier.
- A state proof verifies only for the account asked for, and only if scheme 1 binds its QMDB root to the header's `state_root`.
- A receipt proof verifies only for the block asked for. A kind-0 proof verifies only when its header is the accepted anchor; a kind-1 proof only through the anchor's history root at exactly the anchor's height, for a header below it.
- The HeaderV1 reader, the receipt leaf and scheme 1 are `kestrel-protocol`'s, the single copy (protocol P6). The state proof types are still `kestrel-execution`'s.
- Wallet keys are encrypted at rest, and the recovery words are never written to logs, history or crash reports.
