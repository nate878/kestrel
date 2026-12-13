# M1 PR 1: the protocol crate — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `kestrel-protocol` holds the single copy of Kestrel's transaction, header, block and genesis encodings (protocol spec P1–P6), plus the HeaderV1 reader, the receipt leaf and state scheme 1 moved out of `kestrel-execution` (STATUS item 8).

**Architecture:** Plain byte codecs with explicit offsets and bounds checked before any allocation, no Commonware runtime or storage engine. The Commonware `simplex::Context` stays opaque bytes here; `kestrel-consensus` decodes and re-encodes it. Delivered as four stacked pull requests (1a–1d), each building and passing on its own, about 400 lines of logic each.

**Tech Stack:** Rust 2024, `commonware-cryptography` 2026.11.0 (SHA-256), `commonware-storage` 2026.11.0 with `default-features = false` (BMT only; see decision D-1), `kestrel-crypto` (I1 IDs, composite context), `serde_json` (dev, vectors), cargo-fuzz.

**Spec:** `docs/spec/protocol.md` (P1–P6), with `docs/spec/wallet-trust.md` (HeaderV1, committee record), `docs/spec/crypto.md` (I1, A1), `docs/spec/execution.md` (V, BV, genesis state) and decision 0033 (PR 1).

## Owner decisions (approved 2026-12-12)

- **D-1 (P6 wording, blocks 1a):** `tx_root` and `receipts_root` are Commonware BMT roots, and the BMT lives in `commonware-storage`. With `default-features = false` that crate builds `bmt` without `commonware-runtime` or any storage engine (`storage/Cargo.toml`, `std` feature; `storage/src/lib.rs:130-137`). P6's check ("lists no Commonware storage or runtime crate") would forbid it. **Approved:** P6 reads "no `commonware-runtime`, and no `std` feature on `commonware-storage`"; the crate uses Commonware's BMT.
- **D-2 (P5 split, blocks 1d's header part):** the genesis header needs the state root of the genesis accounts, which needs PR 2's balance leaf and key record. Its coding commitment and W1 check need `kestrel-consensus`. **Approved:** 1d decodes and checks the genesis body (every P5 item except W1) and computes `chain_id`. The genesis header, coding commitment, W1 check and P5's full vector land in PR 2.
- **Review budgets:** 1a is a pure move: CI only, no Codex round, and its PR says nothing changed behaviour. 1b–1d follow the normal budgets.

## Global Constraints

- Integers unsigned big-endian, fixed width; no varints outside Commonware's encodings.
- `BLOCK_MAX` 1,048,576; `TX_MAX` 8,192; `TX_MIN` 2,662; header 281 bytes (at most 1,024); context at most 1,536 bytes; `MAX_TXS` 392; genesis committee 4–127, at most 512 accounts.
- A transfer is 2,662 bytes, 4,040 with first-send keys; `keys` is 1,378 bytes; signature 2,484 bytes; `auth_suite` and key `suite` are `0x0001`.
- Tags: `KESTREL-TX-BYTES`, `KESTREL-CONTEXT`, `KESTREL-BLOCK`, `KESTREL-CHAIN-ID`, `KESTREL-COMMITTEE`, `KESTREL-RECEIPT`, `KESTREL-STATE`.
- No `unwrap`, `expect` or `panic!` reachable from input; errors carry context; files under about 500 lines.
- A length is checked against its limit before anything is allocated for it (P2).

## Review Focus

1. A `tx_count`, `tx_len`, `header_len`, `context_len` or `account_count` at its type's maximum: refused with no allocation (P2), owned by 1c and 1d.
2. A block whose framed `tx_len` disagrees with the transaction's own `payload_len`: malformed, not resynchronized (1c `tx_len_must_match_transaction`).
3. Trailing bytes after any structure, including one byte after a valid block: malformed (1b, 1c, 1d `trailing_byte_rejected`).
4. `keys_flag` values 2–255 and unknown `tx_type`, including the reserved `0x0000` tip-receipt type: malformed or refused as a transaction (1b).
5. Genesis balances summing past `u64::MAX`, and accounts equal or out of order: refused (1d).

---

## PR 1a: move the shared readers into `kestrel-protocol`

### Task 1a.1: header reader, receipt leaf and scheme 1

**Files:**
- Create: `crates/protocol/src/header.rs` (from `crates/execution/src/store/block.rs:15-18,121-167`), `crates/protocol/src/receipts.rs` (from `crates/execution/src/receipts.rs`, with its tests and `vectors/receipts-root.json`), `crates/protocol/src/state.rs` (`SCHEME_1`, `scheme1` from `crates/execution/src/state/mod.rs:82-…`).
- Modify: `crates/protocol/Cargo.toml`, `crates/protocol/src/lib.rs`, `crates/protocol/README.md`; `crates/execution` and `crates/wallet` import from `kestrel_protocol` (re-exports removed, not kept); `fuzz/Cargo.toml`.
- Modify: `.github/workflows/ci.yml` (job step `protocol_has_no_storage`).

**Interfaces:**
- Produces: `kestrel_protocol::header::{HEADER_PREFIX: usize = 249, HEADER_MAX: usize = 1_024, HEADER_VERSION: u8 = 0x01, Header, Header::decode(&[u8]) -> Result<Header, HeaderError>, block_digest(&[u8]) -> Digest}`; `kestrel_protocol::receipts::{RECEIPT_BYTES, Receipt, Proof, leaf, tree, root, proof}`; `kestrel_protocol::state::{SCHEME_1, scheme1(&Digest) -> Digest}`. `HeaderError::{Length(usize), Version(u8)}`; `kestrel-execution`'s `decode_header` maps it onto its unchanged `Reject::{HeaderLength, HeaderVersion}`.

- [ ] **Step 1:** move the code and its tests unchanged except paths; `git mv` the vector file.
- [ ] **Step 2:** run `cargo nextest run -p kestrel-protocol -p kestrel-execution -p kestrel-wallet`. Expected: every moved test passes, including `receipts-root.json` and the wallet's proof vectors, byte for byte.
- [ ] **Step 3:** add the CI step: `cargo tree -p kestrel-protocol -e normal --prefix none | grep -E '^commonware-runtime'` must find nothing, and `cargo tree -p kestrel-protocol -e features -i commonware-storage | grep '"std"'` must find nothing.
- [ ] **Step 4:** `cargo clippy -p kestrel-protocol -p kestrel-execution -p kestrel-wallet --all-targets --locked -- -D warnings`; commit.

## PR 1b: the transaction (P1, P2, P3)

### Task 1b.1: `Transaction` decode and encode

**Files:**
- Create: `crates/protocol/src/tx.rs`, `crates/protocol/src/tx_tests.rs`, `crates/protocol/vectors/protocol-transaction.json`, `fuzz/fuzz_targets/protocol_transaction_decode.rs`.

**Interfaces:**
- Consumes: `kestrel_crypto::{context::{ChainId, CompositeContext, CompositeRole}, id::message_id, composite::{PUBLIC_KEY_LEN, SIGNATURE_LEN}}`.
- Produces: `TX_MAX = 8_192`, `TX_MIN = 2_662`, `KEYS_BYTES = 1_378`; `enum TxType { Transfer }`; `struct Keys { public_key: [u8; 1_344], recovery: [u8; 32] }`; `struct Transfer { recipient: [u8; 32], amount: u64, reference: u64 }`; `struct Transaction { chain_id: ChainId, sender: [u8; 32], nonce: u64, recent: [u8; 32], max_fee_per_byte: u64, tip: u64, keys: Option<Keys>, transfer: Transfer, signature: [u8; 2_484] }`; `Transaction::decode(&[u8]) -> Result<Transaction, TxError>`, `encode(&self) -> Vec<u8>`, `message(&self) -> &[u8]` (M, every byte before `signature`, kept from decode), `id(&self) -> [u8; 32]` (`message_id(CompositeContext::new(Tx, chain_id), M)`). Signature verification is the execution spec's (V), not here.

- [ ] **Step 1: failing tests** in `tx_tests.rs`: `transfer_round_trips` (2,662 and 4,040 bytes); `tx_id_ignores_signature` (two signature byte strings over one M give one ID); `trailing_byte_rejected`; `keys_flag_2_rejected`; `tip_receipt_type_refused` (`tx_type` 0x0000); `reserved_type_refused` (0x0002, 0x0010, 0x0020, 0x0100); `payload_len_mismatch_rejected`; `unknown_suite_rejected` (key suite and `auth_suite` 0x0002); `version_2_rejected`; `over_tx_max_rejected_before_allocation`.
- [ ] **Step 2:** run `cargo nextest run -p kestrel-protocol tx_`. Expected: FAIL (`Transaction` not defined).
- [ ] **Step 3:** implement in `tx.rs`; the decoder reads fixed offsets from the spec's table and never allocates beyond the input slice.
- [ ] **Step 4:** the vector file: one valid transfer with and without keys (hex bytes, ID), and one entry per rejection in Step 1, generated by a `#[test] #[ignore] fn write_vectors` and checked by `vectors_match`.
- [ ] **Step 5:** fuzz target: decode arbitrary bytes; anything accepted re-encodes to itself (P1).
- [ ] **Step 6:** tests, clippy, `cargo +nightly fuzz build protocol_transaction_decode`; commit.

## PR 1c: header, block, context digest and limits (P1, P2, P4)

> **As built:** the limits live in `block.rs` (no `limits.rs`). `HeaderM1` is a whole typed header (every HeaderV1 field and `context_digest`) with `encode`/`decode`/`digest`, not a wrapper around `Header`, so blocks can be built in tests and in PR 3. `canonical_context::<D>` returns a Simplex `Context<D, ValidatorKey>`, generic over the parent digest D: no spec pins the coding scheme, so PR 2 plugs in the block type's coded commitment. Tests use a thread-local allocation counter (`alloc_count.rs`, as `kestrel-consensus`'s tests do).

### Task 1c.1: the M1 header and the block

**Files:**
- Create: `crates/protocol/src/block.rs`, `crates/protocol/src/block_tests.rs`, `crates/protocol/src/limits.rs`, `crates/protocol/vectors/protocol-block.json`, `fuzz/fuzz_targets/protocol_block_decode.rs`.
- Modify: `crates/protocol/src/header.rs` (M1 header: HeaderV1 prefix plus `context_digest` at 249, 281 bytes).
- Create in `kestrel-consensus`: `crates/consensus/src/context.rs` with `canonical_context(bytes: &[u8]) -> Result<simplex::types::Context<…>, ContextError>` (decode with Commonware's codec, re-encode, compare bytes).

**Interfaces:**
- Consumes: 1a's `header`, `receipts` (BMT builder pattern), 1b's `Transaction`.
- Produces: `limits::{BLOCK_MAX = 1_048_576, HEADER_M1 = 281, CONTEXT_MAX = 1_536, MAX_TXS = 392}`; `struct HeaderM1 { prefix: header::Header, context_digest: Digest, bytes: Vec<u8> }` with `decode`/`encode`; `struct Block { header: HeaderM1, context: Vec<u8>, txs: Vec<Transaction> }` with `decode(&[u8]) -> Result<Block, BlockError>`, `encode`, `digest() -> Digest` (`H("KESTREL-BLOCK", header)`); `tx_root(&[Vec<u8>]) -> Digest` (BMT over `H("KESTREL-TX-BYTES", exact tx)`); `context_digest(&[u8]) -> Digest` (zero for empty context). `MAX_TXS` is computed from the spec's formula in a `const` and asserted equal to 392.

- [ ] **Step 1: failing tests:** `context_changes_digest`; `signature_bytes_change_digest` (via `tx_root`); `lengths_bounded_before_allocation` (`tx_count` 2³² − 1, `tx_len` 8,193, `header_len` 1,025, `context_len` 1,537); `tx_len_must_match_transaction`; `trailing_byte_rejected`; `max_txs_is_392`; `empty_block_round_trips`; `max_block_round_trips` (392 transfers fit `BLOCK_MAX`). In `kestrel-consensus`: `context_round_trips`, `context_noncanonical_rejected` (a varint re-encoded longer).
- [ ] **Step 2:** run; expected FAIL.
- [ ] **Step 3:** implement; `decode` checks each length prefix against its limit before reserving, and reserves `tx_count` only after `tx_count ≤ MAX_TXS`.
- [ ] **Step 4:** vectors (empty block, one transfer, `MAX_TXS` transfers as a seed plus digest to keep the file small; each rejection), and the fuzz target.
- [ ] **Step 5:** tests for `kestrel-protocol` and `kestrel-consensus`, clippy, fuzz build; commit.

## PR 1d: the genesis body (P5, body part)

> **As built:** `Genesis { time_ms, epoch_length, fee_per_byte, sig_fee, creation_fee, committee_record, payouts: Vec<Address>, accounts }`, with `GenesisAccount { address: Address, balance, keys }`. The A1 check uses the new `Address::wallet_account_from_fingerprint` in `kestrel-crypto`. The record's head (version, epoch 0, activation height 1, count 4–127) is checked here, and its members in PR 2 (W1). `committee_hash` moves to PR 2 with the genesis header. The vector publishes rejections as edits to a small body. A fuzz target, `protocol_genesis_decode`, is added because every wire format has one.

### Task 1d.1: decode and check the genesis body

**Files:**
- Create: `crates/protocol/src/genesis.rs`, `crates/protocol/src/genesis_tests.rs`, `crates/protocol/vectors/protocol-genesis.json`.

**Interfaces:**
- Consumes: `kestrel_crypto::address::Address::wallet_account` (A1, to check keys hash to their account), 1b's `Keys`.
- Produces: `struct Genesis { time_ms: u64, epoch_length: u64, fee_per_byte: u64, sig_fee: u64, creation_fee: u64, committee_record: Vec<u8>, payouts: Vec<[u8; 32]>, accounts: Vec<GenesisAccount> }`; `struct GenesisAccount { addr_hash: [u8; 32], balance: u64, keys: Option<Keys> }`; `Genesis::decode(&[u8]) -> Result<Genesis, GenesisError>`; `chain_id(body: &[u8]) -> ChainId` (`H("KESTREL-CHAIN-ID", body)`); `committee_hash(record) -> Digest` (`H("KESTREL-COMMITTEE", record)`).

- [ ] **Step 1: failing tests:** `genesis_512_accounts_round_trips` and its `chain_id`; one rejection each for accounts out of order, equal accounts, balance sum past `u64::MAX`, keys that do not hash to their account, `activation_height` ≠ 1, epoch ≠ 0, committee count 3 and 128, payouts ≠ count, L ≠ 2⁶³, `account_count` 513 (no allocation), trailing byte.
- [ ] **Step 2–4:** run (FAIL), implement, run (PASS); the record is checked for layout, epoch 0 and `activation_height` 1 here, and for W1 in `kestrel-consensus` (PR 2, D-2).
- [ ] **Step 5:** the body part of `protocol-genesis.json`; tests, clippy; commit.

## After 1d

- README for `kestrel-protocol`: what it owns, its public interface, its invariants (spec reference `docs/spec/protocol.md`, replacing `formats.md`).
- STATUS: item 8 done; the wallet still depends on `kestrel-execution` for state-proof types (`AbsentProof`, `PresentProof`, `Key`, `Value`, `history::INACTIVE_PEAKS`), which need Commonware's QMDB and so its runtime until upstream issue draft 4 lands.
