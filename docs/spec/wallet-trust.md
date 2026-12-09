# Spec: wallet trust

Status: draft
Owner approval: pending

## Purpose

The CLI wallet shows a balance or a payment only after it has checked the data itself. It trusts the validators' finality certificates and three owner-held offline keys, and nothing else: no public node and no server. This spec fixes the formats and rules behind that:
- the trust anchors and how they are revoked;
- checkpoints and how long the wallet trusts one;
- the terminal epoch header that hands trust from one validator set to the next;
- the wallet's three promises (authenticity, freshness, history) and what the CLI shows when one fails;
- the proofs a public node serves and the proof the wallet saves;
- what validators keep so that those proofs stay available for 7 days.

## Scope

**Covers:** the items in Purpose, their byte layouts, the sizes at 7 and 20 validators, and the S4 test plan.

**Does not cover (owned elsewhere):**
- the Patch 2 certificate format, the quorum rule and the composite verifier (consensus and crypto specs). The wallet uses the same verifier as validators;
- how the committee is chosen, the epoch length, and slashing evidence (staking spec, M3);
- the transaction envelope and the fields of the header beyond those defined here (protocol spec);
- the account value encoding and the execution of receipts (execution spec);
- signed releases and the updater (M4).

**Not built:**
- coordinated restart (M4; placeholder below, decision 0007);
- archive nodes;
- proof that a node returned *every* receipt for an account (open question 5).

## Build order

All formats below are fixed now, because validators write them into headers and storage from the first block. The wallet's use of them is staged (decision 0015):

| Milestone | Wallet builds | Validators and nodes build |
| --- | --- | --- |
| M2 | Finality certificate verification against the genesis committee (no epochs yet); balance and absence proofs (S1–S2); the freshness promise (P2); chain-ID refusal (X1) | Every header field, including `receipts_root`, `history_root` and `next_committee`; the state commitment; serving the latest header, its certificate and state proofs |
| M3 | Epoch handoff and catch-up (E1–E5); checkpoints and the trust window (C1–C6) | Terminal headers with committee records; checkpoint issuance |
| M4 | Trust updates and revocation (A3–A6); coordinated restart | Release-key tooling |
| M4–M5 | Receipt proofs, recent and old (H1–H3); saved proofs and the history promise (P3); phrase-only restore of 7 days (RT6) | Retention and serving (RT1–RT5) |

Until M4, `kestrel send` reports a payment as verified when a certified state shows the sender account's nonce at or past the payment's nonce (S1); `kestrel history` labels its entries "unverified". Spike S4 still tests every format before M1 (Test plan), so the staged parts are designed and measured before code depends on them.

## Definitions

- **CW `path:line`**: a location in `commonwarexyz/monorepo` at `2a4fd93` (tag v2026.11.0).
- **Composite**: the RFC 10073 MLDSA44-Ed25519-SHA512 signature, suite `0x0001`. Public key 1,344 bytes (ML-DSA-44 1,312 ‖ Ed25519 32); signature 2,484 bytes (2,420 ‖ 64).
- **SLH-DSA**: standalone SLH-DSA-SHA2-128s (FIPS 205, pure mode with context). Public key 32 bytes; signature 7,856 bytes.
- **H(tag, x)**: `SHA-256(tag ‖ x)`, where `tag` is ASCII without a terminator.
- **Block digest**: `H("KESTREL-BLOCK", header_bytes)`. It is the block's `Digestible` digest, which Commonware's coding commitment carries in its first 32 bytes (CW `consensus/src/types.rs:963-979`, `1021-1024`).
- **Certified time**: a header's `timestamp_ms`, set by the proposer and bounded by voters (design, Transaction format).
- **Committee**: an epoch's ordered composite keys with integer weights. W is the total weight; Q = ⌊2W/3⌋ + 1.
- **Finalization**: Commonware's `Finalization` = `Proposal` ‖ certificate (CW `consensus/src/simplex/types.rs:1496-1501`, `1591-1596`). Its certificate is Patch 2's.
- **Terminal header**: the header at the last height of an epoch, which commits the next committee.
- **Anchor**: a header the wallet has verified, kept with its finalization, or a header named by a checkpoint.
- **Trust state**: the wallet's durable trust record (format below).
- **Trust log**: the wallet's append-only store of anchors and committee records, which saved proofs refer to.
- **Release key R, backup key B, checkpoint key C**: the owner's three offline SLH-DSA keys.
- **Window**: how long an anchor stays usable, 154 h (C3).

## State and formats

All integers are big-endian unless they are Commonware varints. Every decoder rejects trailing bytes and inputs over the stated maximum before allocating.

### Offline-key signature context

The signer spec's SLH-DSA context layout (`docs/spec/signer.md`, Context for authority signatures):

```
ctx = "KESTREL" ‖ layout u8 = 0x01 ‖ protocol_ver u16 = 0x0001 ‖ role_len u8 ‖ role ‖ chain_id [32]
```

| Role | Signer | chain_id | ctx length | Built |
| --- | --- | --- | --- | --- |
| `checkpoint` | C | The chain the checkpoint is for | 53 | M3 |
| `trust-update` | R, or B after R is revoked | 32 zero bytes: an update applies to every chain of the network, across testnet resets | 55 | M4 |
| `release-genesis` | R | Reserved for coordinated restart | — | M4 |
| `release-binary` | R | Reserved for signed releases | — | M4 |

Each network (testnet, and later mainnet) has its own R, B and C, never shared.

### Header fields this spec requires (HeaderV1)

The protocol spec owns the header. It must start with these fields, at these offsets, and may append fields after them. The whole header is at most 1,024 bytes, and the block digest hashes all of it.

| Offset | Size | Field | Meaning |
| --- | --- | --- | --- |
| 0 | 1 | `version` | `0x01` |
| 1 | 32 | `chain_id` | `H("KESTREL-CHAIN-ID", genesis_body)` |
| 33 | 8 | `height` | Genesis is 0 |
| 41 | 8 | `epoch` | The epoch this height belongs to (Commonware `Epocher`, CW `consensus/src/types.rs:754-778`) |
| 49 | 8 | `timestamp_ms` | Certified time, milliseconds since the Unix epoch; greater than the parent's |
| 57 | 32 | `parent` | Block digest at `height − 1`; zero for genesis |
| 89 | 32 | `tx_root` | Protocol spec |
| 121 | 32 | `receipts_root` | Commonware BMT root over this block's receipt leaves (F3) |
| 153 | 32 | `state_root` | State commitment after this block (F2) |
| 185 | 32 | `history_root` | Commonware MMR root over the block digests of heights `0 … height − 1` (F4; decision 0011) |
| 217 | 32 | `next_committee` | Genesis: H("KESTREL-COMMITTEE", committee record of epoch 0). Terminal header of epoch e: the same over the record of e + 1. Every other header: 32 zero bytes |

Fixed part: 249 bytes.

### Committee record

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `version = 0x01` |
| 1 | 8 | `epoch` |
| 9 | 8 | `activation_height`: the first height of `epoch` = the committing header's height + 1 |
| 17 | 2 | `count`, 1 ≤ count ≤ 128 |
| 19 | 1,354 × count | members, each `suite u16 = 0x0001 ‖ public key [1,344] ‖ weight u64` |

Members are in strictly ascending order of their public-key bytes, which is the order of Commonware's sorted, de-duplicated participant `Set` (CW `utils/src/ordered.rs:38-40`, `139-145`; `cryptography/src/certificate.rs:394-395`). A certificate's signer index is a position in this order. Every weight is at least 1, and W fits in a u64.

Size: 19 + 1,354 × count bytes; 9,497 at 7 members, 27,099 at 20, at most 173,331.

### Finalization (as served)

Commonware's encoding (CW `simplex/types.rs:1591-1616`): `Proposal` = epoch varint ‖ view varint ‖ parent view varint ‖ payload (CW `types.rs:712-735`). The payload is Commonware's 100-byte coding commitment, `block digest ‖ coding root ‖ context digest ‖ coding config` (CW `consensus/src/types.rs:957-979`), because Kestrel uses coded block spreading. The certificate follows (Patch 2: a signer bitmap, then one composite signature per signer). Maximum size: 128 × 2,484 + 128 bytes.

### State proof (F2)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `format = 0x01` |
| 1 | 2 | `scheme = 0x0001` |
| 3 | 1 | `kind`: 0 present, 1 absent |
| 4 | 24 | `account`: the 24-byte address hash |
| 28 | 32 | `qmdb_root` |
| 60 | 4 | `body_len`, at most 16,384 |
| 64 | body_len | kind 0: `value_len u32 ‖ value ‖ KeyValueProof`; kind 1: `ExclusionProof` |

The proofs are Commonware's `current::ordered` codec encodings (CW `storage/src/qmdb/current/ordered/proof.rs:46-52`, `127-137`, `75-80`, `167-190`), not QMDB's disk layout. They are decoded with at most `MAX_PROOF_DIGESTS_PER_ELEMENT` = 122 digests (CW `storage/src/merkle/proof.rs:1253-1256`) and a value of at most 4,096 bytes.

**Scheme 1** (decision 0014): `state_root = H("KESTREL-STATE", scheme u16 ‖ qmdb_root)`, where `qmdb_root` is the root of a QMDB `current::ordered` database with:
- the MMR family, SHA-256 and `Bagging::ForwardFold`;
- 32-byte bitmap chunks;
- key = the 24-byte account hash;
- value = the execution spec's account encoding.

S4 confirms these parameters before approval. A future QMDB change that alters roots becomes scheme 2, activated at a height, never a silent change.

### Receipt (provisional; the execution spec adopts or supersedes it)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `version = 0x01` |
| 1 | 32 | `tx_id`: the transaction's message hash, never its signature bytes |
| 33 | 1 | `status`: 0 applied, otherwise a failure code |
| 34 | 2 | `tx_type` |
| 36 | 24 | `sender` |
| 60 | 8 | `sender_nonce` |
| 68 | 8 | `fee_paid` |
| 76 | 24 | `recipient`; zero if none |
| 100 | 8 | `amount`; zero if none |
| 108 | 8 | `reference`; zero if none |

116 bytes. Leaf digest `H("KESTREL-RECEIPT", receipt)`.

`receipts_root` is the Commonware BMT root over the leaf digests in transaction order, `H(leaf_count ‖ tree_root)` with position-hashed leaves (CW `storage/src/bmt/mod.rs:1-15`, `104-113`). An empty block uses the BMT root of zero leaves (CW `bmt/mod.rs:116-121`).

### Receipt proof (H1)

| Field | Size |
| --- | --- |
| `format = 0x01` | 1 |
| `receipt` | 116 |
| `index u32` | 4 |
| `bmt_leaf_count u32` ‖ `n u8` (≤ 32) ‖ n × 32 siblings | 5 + 32n |
| `header_len u16` ‖ `header` | 2 + ≤ 1,024 |
| `anchor_kind u8`: 0 = the header is itself an anchor; 1 = through history | 1 |
| kind 1 only: `anchor_digest [32]` ‖ `mmr_leaves u64` ‖ `m u8` (≤ 122) ‖ m × 32 digests | 41 + 32m |

A served receipt proof comes with an **anchor bundle** (`header_len u16 ‖ header ‖ finalization`) unless the wallet already holds that anchor. A **saved proof** is the receipt proof alone. Its anchor is in the trust log.

### Checkpoint (C1)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `format = 0x01` |
| 1 | 8 | `epoch`: the epoch whose terminal header this is |
| 9 | 8 | `height` |
| 17 | 32 | `block_digest` |
| 49 | 8 | `timestamp_ms`: that header's certified time |

57 bytes, followed by C's SLH-DSA signature under `ctx(checkpoint, chain_id)`: 7,913 bytes in total.

### Trust update (A3; decision 0012)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `format = 0x01` |
| 1 | 8 | `seq u64` |
| 9 | 1 | `action`: 1 set checkpoint key; 2 revoke release key |
| 10 | 2 | `key_len`: 32, or 0 for "no checkpoint key"; always 0 for action 2 |
| 12 | key_len | new SLH-DSA checkpoint public key |

It is followed by an SLH-DSA signature under `ctx(trust-update, 0³²)`: at most 7,900 bytes in total.

### What the binary pins

- `network` name and `chain_id`;
- the genesis header and the committee record of epoch 0;
- R, B and C public keys, and `pinned_seq`, the trust-update sequence they reflect;
- from M3, the latest checkpoint at build time;
- the list of public nodes.

### Trust state (wallet file, checksummed)

- `chain_id`, `seq`, `authority` (R or B), `checkpoint_key` (C or none);
- the highest accepted checkpoint, with its signature;
- the current anchor (header, finalization), its committee record, and the latest verified height.

The trust log lives beside it: anchors and committee records, append-only, each record checksummed.

## Rules

### Trust anchors

A1. The wallet trusts exactly: the committees it reaches from the pinned genesis or an accepted checkpoint through E1–E5; C for checkpoints (C1–C6); and the release authority for trust updates (A3–A6). A public node's word is never trusted, except under `--trust-node`, where every value is labelled unverified.
- Proved by: `kestrel-wallet` test `trust_node_output_is_labelled`; T3 and T4.

A2. Each offline key signs only under its own role (context table). A signature under one role never verifies under another, or under the signer spec's `authority-rotate`.
- Proved by: crypto vector `context-separation.json`, extended with the four roles here.

A3. A trust update is valid only if all of these hold:
- `seq` is greater than the stored `seq`;
- action 1 is signed by the current authority, with `seq < 2⁶³` when the authority is R and `seq > 2⁶³` when it is B;
- action 2 has `seq = 2⁶³` exactly, `key_len = 0`, and is signed by R;
- the encoding is canonical.
- Proved by: vectors `wallet/vectors/trust-update-*.json` (each condition, plus B signing before R is revoked).

A4. Accepting action 1 sets `checkpoint_key`. Accepting action 2 makes B the authority and clears `checkpoint_key` until B sets one. R is never trusted again. R signs its own revocation when it is created, and the owner stores it offline (decision 0012). A compromised R can therefore at worst hand over to B early.
- Proved by: `kestrel-wallet` tests `revocation_clears_checkpoint_key`, `revoked_release_key_ignored`.

A5. On start, if `pinned_seq` is greater than the stored `seq`, the wallet replaces the stored keys, authority and `seq` with the binary's. Otherwise it keeps the stored state. A newer binary is how the owner re-keys after B is used.
- Proved by: `kestrel-wallet` tests `newer_binary_pins_win`, `older_binary_keeps_stored_state`.

A6. Public nodes serve at most two trust updates: R's revocation, if one exists, and the latest action 1. The wallet applies them in `seq` order.
- Proved by: `kestrel-wallet` test `applies_revocation_then_backup_update`.

### Checkpoints and the trust window

C1. The owner signs a checkpoint with C at least every 72 h. Each checkpoint names the newest terminal header finalized at signing time, whose certified time must be at most 6 h old. Heights strictly increase across checkpoints. Public nodes serve the latest checkpoint, and every release pins one.
- Proved by: checkpoint tool test `refuses_old_or_non_terminal_header`.

C2. The wallet accepts a checkpoint only if all of these hold:
- the signature verifies under the current `checkpoint_key`;
- `height` is greater than the stored checkpoint's height;
- the header it names is fetched, hashes to `block_digest`, and has the same `epoch`, `height` and `timestamp_ms`, a non-zero `next_committee`, and the pinned `chain_id`;
- the committee record matches `next_committee` (E3);
- it is within the window (C3).
It then stores the checkpoint as the highest accepted. It never replaces it with a lower one.
- Proved by: T4; vectors `wallet/vectors/checkpoint-*.json`.

C3. An anchor with certified time T is usable only while `now < T + Window`, where Window = U − E − K = 168 h − 12 h − 2 h = 154 h:
- U is unbonding (7 days);
- E is a margin for evidence delay, so that a conflicting certificate can land on chain before the stake that signed it is free;
- K is a margin for error in the wallet's clock.

Online wallets refresh the anchor on every verified query. The window binds only after time offline. The constants are testnet defaults (open question 3).
- Proved by: `kestrel-wallet` tests `anchor_usable_until_window`, `anchor_refused_after_window`.

C4. **Precedence.** While the wallet's own anchor is usable, it catches up through handoffs (E1–E5) and does not adopt a checkpoint. It adopts a checkpoint only when its own anchor has expired, or is older than the checkpoint and catch-up from it fails for lack of data. When a checkpoint names an epoch for which the trust log holds a verified terminal header, the two digests must match.
- Proved by: `kestrel-wallet` tests `own_anchor_preferred_over_checkpoint`, `checkpoint_cross_checked_against_trust_log`.

C5. Two validly signed checkpoints for one epoch with different digests, or a checkpoint that differs from a verified terminal header, raise a **trust alarm**. The wallet keeps its stored state, adopts neither, and stops every verified command with `TRUST ALARM: the checkpoint for epoch 41 conflicts with the chain this wallet verified. Do not send. Report this to the Kestrel maintainers.`
- Proved by: T4 (cases c and d).

C6. When the anchor has expired and no usable checkpoint is available, the CLI shows: `Cannot verify: this wallet last verified the chain 9 days ago, longer than its 6-day trust window. Update kestrel, or run kestrel checkpoint import <file>.` `kestrel checkpoint import` applies C2 to a checkpoint from a file.
- Proved by: CLI snapshot test `trust_expired_screen`.

### Epoch handoff and catch-up

E1. The committee of epoch 0 is the record the pinned genesis header commits to. The committee of epoch e + 1 is the record committed by the terminal header of epoch e, which epoch e's committee finalized. The wallet accepts a new committee only this way.
- Proved by: T3.

E2. A header H with finalization F is **verified** under committee C_e only if all of these hold:
- `H.chain_id` is the pinned chain ID and `H.epoch = e`;
- `F.proposal.round.epoch = e`. Commonware's marshal places a block only in the epoch that contains its height (CW `consensus/src/marshal/application/validation.rs:83-91`, used at `marshal/coding/validation.rs:94`);
- the first 32 bytes of `F.proposal.payload` equal H's block digest;
- the certificate verifies with Patch 2's verifier (CW `cryptography/src/certificate.rs:259-273`; `Finalization::verify`, CW `simplex/types.rs:1551-1568`). The finalize subject is under the chain's namespace and `_FINALIZE` (CW `consensus/src/simplex/scheme/mod.rs:145-175`), the signers are distinct members of C_e, and their weights sum to at least Q_e;
- `next_committee` is zero unless H is terminal or genesis.
- Proved by: vectors `wallet/vectors/handoff-reject-*.json`, one per condition.

E3. A terminal header T of epoch e, verified under C_e, hands over to the committee record R only if all of these hold:
- `H("KESTREL-COMMITTEE", R) = T.next_committee`;
- `R.epoch = e + 1` and `R.activation_height = T.height + 1`;
- R is canonical: ascending unique keys, suite `0x0001` with canonical keys (crypto spec), weights ≥ 1, W ≤ u64, and 1 ≤ count ≤ 128.

When the staking spec uses a fixed-length epocher (CW `consensus/src/types.rs:780-835`), T's height must also equal `last(e)`.
- Proved by: vectors `handoff-valid.json` and `handoff-reject-*.json`.

E4. **Catch-up.** Starting from a usable anchor in epoch e:
1. Fetch the latest finalized header L and its finalization.
2. For each epoch from e to `L.epoch − 1`, fetch one bundle: the terminal header, its finalization and the next committee record. Verify it with E2 and E3, then write the new committee and the terminal anchor to the trust log, and sync, before going on.
3. Verify L under `C_{L.epoch}` with E2.

No block between terminal headers is fetched. A run covers at most 64 epochs. More needs a checkpoint. A failure leaves the stored state at the last verified epoch.
- Proved by: `sim::wallet::catch_up_one_bundle_per_epoch` (asserts the request count), `kestrel-wallet` test `catch_up_crash_resumes_from_last_epoch`.

E5. The wallet never accepts a header lower than its latest verified height as "latest". A node that serves one is treated as behind, and the wallet tries the next node.
- Proved by: `kestrel-wallet` test `older_latest_header_is_node_behind`.

### Balance and absence proofs (S)

S1. A balance is the value in a state proof of kind 0 for the account, verified against the `state_root` of a header verified by E2:
- `state_root = H("KESTREL-STATE", scheme ‖ qmdb_root)` with `scheme = 1`;
- `KeyValueProof::verify(key, value, qmdb_root)` holds (CW `qmdb/current/ordered/proof.rs:59-75`).

An account that does not exist is shown as a zero balance only through a kind-1 proof: `ExclusionProof::verify(key, qmdb_root)` (CW `proof.rs:148-170`; generated at CW `current/ordered/db.rs:134-165`), including the empty-database `Commit` variant.

`kestrel send` reports verified once a verified state shows the sender's nonce past the payment's nonce (M2–M3), or once the history promise holds (M4 on).
- Proved by: vectors `wallet/vectors/state-proof-*.json` (present, absent between neighbours, absent in an empty database, wrong scheme, wrong root, wrong key, tampered value); T1.

S2. Nodes serve state proofs only against the state of a finalized header, with that header and its finalization in the same response. QMDB `current` proves only against its current root (CW `qmdb/current/mod.rs:26-31`), so no historical state proof is needed or used.
- Proved by: `kestrel-node` test `state_proof_matches_served_header`.

### Receipt proofs and history (H)

H1. A receipt proof is valid only if all of these hold:
- the receipt leaf verifies at `index` against `header.receipts_root` with Commonware's BMT verifier (CW `bmt/mod.rs:565-631`);
- the header is
  - kind 0: an anchor verified by E2, or
  - kind 1: covered by an anchor A verified by E2, with `mmr_leaves = A.height`, `inactive_peaks = 0`, and `Proof::verify_element_inclusion(Standard<Sha256>(ForwardFold), loc = header.height, element = block digest, root = A.history_root)` (CW `storage/src/merkle/proof.rs:59-68`, `138-152`; leaf hashing CW `merkle/hasher.rs:44-47`).
- Proved by: vectors `wallet/vectors/receipt-proof-*.json`; T2.

H2. Before the CLI reports a payment as verified, the wallet writes its saved proof and the anchor it refers to into the trust log and syncs. A saved proof re-verifies with no network, from the binary's pins plus the trust log. The trust log is never pruned while a saved proof refers to it.
- Proved by: `kestrel-wallet` tests `verified_only_after_saved_proof_synced`, `saved_proof_reverifies_offline`.

H3. `kestrel history` shows each receipt as verified only through H1. It shows entries the node returned. Their completeness is not proven (open question 5).
- Proved by: CLI snapshot test `history_labels`.

### The three promises (P)

P1. **Authenticity.** Every value shown comes from E2, S1 or H1. When a check fails, the wallet tries each configured node at most once per command. When every node fails: `Could not verify: every node sent data that failed verification (last: node2.example, invalid finality certificate).`, exit status 2. Nothing unverified is shown, except under `--trust-node`, where values carry `UNVERIFIED`.
- Proved by: CLI snapshot test `all_nodes_fail_screen`; `kestrel-wallet` test `bad_node_skipped`.

P2. **Freshness.** A result is fresh when its header's certified time is within F = 60 s of the local clock. Otherwise the result is still shown, marked:
- older: `Balance 12.50 KSTL (stale: newest verified block is 4 min old; the chain may be halted or nodes behind)`;
- newer than the clock by more than F: `(stale: your clock is 3 min behind the chain; check the system time)`.
- Proved by: CLI snapshot tests `stale_old_header`, `stale_clock_behind`.

P3. **History** (M4 on). A payment is "verified" only after H2. Until then the CLI shows `Sent, waiting for proof`. After 30 s: `Sent but not yet verified (tx 3f9a…). Run kestrel history to check again.`
- Proved by: CLI snapshot test `sent_not_verified`.

### Retention (RT; built M4–M5)

Windows are measured by certified time against the newest finalized header, never by the local clock.

RT1. Every validator and public node keeps, for every finalized block from the last 7 days plus 1 hour, the header and its receipts.
- Proved by: T2.

RT2. They keep the history MMR nodes needed to prove any RT1 block against the current `history_root`: those blocks' nodes plus the pinned nodes of the pruned prefix (CW `storage/src/merkle/mem.rs:27-36`).
- Proved by: T2.

RT3. They keep finalizations for 1 hour, and forever for genesis and every terminal header (checkpoints name only terminal headers). Committee records are kept forever. Signed blocks are kept for 1 hour (design, Storage).
- Proved by: `kestrel-node` test `retention_keeps_terminal_finalizations`.

RT4. Public nodes keep an index from account to (height, index) of every RT1 receipt naming it as sender or recipient.
- Proved by: `kestrel-node` test `account_index_window`.

RT5. A node serves a receipt proof older than 1 hour with `anchor_kind = 1` against its newest finalized header, sent with that header's finalization.
- Proved by: T2.

RT6. A wallet restored from its phrase alone gets back its balance and the receipts of the last 7 days, not more. The CLI says: `Restored. History before 2026-12-01 is not available from the network.`
- Proved by: `sim::wallet::phrase_restore_gets_seven_days`.

### Chains and restarts (X)

X1. The chain is the one the binary pins. Any header, finalization or proof with another `chain_id` is refused: `node2.example is on a different chain; skipped.` A binary that pins a new `chain_id` (a testnet reset) makes the wallet start a new trust state and history for that chain. The old chain's saved proofs stay readable and are marked "previous chain". Payment requests for the old chain are refused.
- Proved by: `kestrel-wallet` tests `other_chain_refused`, `reset_starts_fresh_history`.

X2. **Coordinated restart: specified in M4.** It will use the reserved `release-genesis` role. Until then a halted testnet is reset (X1).

### Bounds (B)

B1. The wallet rejects, before allocating:
- a header over 1,024 bytes;
- a committee record over 128 members;
- a finalization over 128 signers;
- a state proof body over 16,384 bytes;
- a receipt proof over 8,192 bytes;
- a response over 4 MiB.

It makes at most one attempt per node per command, and at most 64 catch-up bundles per run.
- Proved by: fuzz targets `fuzz_wallet_header`, `fuzz_committee_record`, `fuzz_state_proof`, `fuzz_receipt_proof`, `fuzz_checkpoint`, `fuzz_trust_update`; test `oversized_inputs_rejected_early`.

## Failure handling

| Event | Result |
| --- | --- |
| A proof, certificate or record fails a check | That node is skipped; P1 |
| No usable anchor and no usable checkpoint | C6 |
| Conflicting checkpoints, or a checkpoint against the trust log | Trust alarm (C5) |
| Trust state or a trust-log record fails its checksum | The wallet stops every verified command, naming the file. It never falls back to the pinned state silently. The way out is a phrase restore (RT6) |
| Crash during catch-up or a proof save | Durable state is at the last synced step (E4, H2) |
| Node returns a lower height, or a different chain | E5, X1 |
| Oversized or malformed input | Rejected before allocation (B1) |
| Disk full while saving | The payment is not reported verified (P3) |

## Security argument

**Assumptions:**
- the binary the user runs is authentic (release signing is M4);
- R, B and C stay offline. At most one of R and C is compromised at a time, and R's pre-signed revocation survives;
- while a committee's stake is bonded, more than two-thirds of its weight is honest, and a conflicting certificate it signs becomes slashable evidence within E (open question 1);
- the wallet's clock is within K of true time;
- the Patch 2 verifier, SHA-256, and Commonware's BMT, MMR and QMDB proof verifiers are sound as pinned.

**Argument:**
- **Authenticity:** every committee comes from the pinned genesis or a C-signed checkpoint through finalized terminal headers (E1–E3), and every value is bound to a header that committee finalized (E2, S1, H1). Forging one needs a quorum of a bonded committee, or C.
- **Long-range forks:** an anchor is used only within U − E − K of its certified time (C3). The committee it trusts therefore still has its stake bonded long enough for evidence to land. Each later committee is introduced by a bonded predecessor.
- **Monotonicity:** the wallet never adopts a lower checkpoint (C2), never treats a lower header as latest (E5), and writes each step durably before the next (E4).
- **A compromised C:** it cannot override a wallet with a usable anchor (C4). A conflict with verified history raises an alarm (C5). R replaces C (A3–A4).
- **A compromised R:** it can only revoke itself early (A4). Its updates stop at `seq < 2⁶³`, and the revocation clears the checkpoint key it may have set.
- **History:** a saved proof binds the receipt to a block finalized by a verified committee, through the BMT and MMR roots in certified headers (H1, H2). IDs are message hashes, so malleable signature bytes cannot change a receipt.
- **Resources:** every input is size-bounded and retries are bounded (B1).

## Sizes

Equal weights; a certificate carries the minimum quorum of signers (5 of 7, 14 of 20). A full set of signers is the maximum (7 or 20). State proofs are estimates for 1 million accounts that S4 replaces with measurements.

| Item | 7 validators | 20 validators |
| --- | --- | --- |
| Committee record (validator set on the device) | 9.5 KB | 27.1 KB |
| Finalization (quorum, maximum) | 12.5 KB, 17.5 KB | 34.9 KB, 49.8 KB |
| Latest header with its finalization | 12.8 KB | 35.1 KB |
| Catching up one epoch (one day with daily epochs): terminal header, finalization, committee | 22.3 KB | 62.2 KB |
| Balance or absence proof (account without stored keys; with them) | ≈ 1.7 KB; ≈ 3.1 KB | same |
| Receipt proof, kind 0 (plus the anchor bundle unless held) | ≈ 0.6 KB | same |
| Receipt proof, kind 1, 7 days at 4 blocks/s (≈ 43 MMR digests) | ≈ 2.0 KB | same |
| Saved proof | 0.6–2.0 KB | same |
| Checkpoint; trust update | 7.9 KB; ≤ 7.9 KB | same |
| S4 balance from a 6-day-old checkpoint: checkpoint, its header and committee, 7 catch-up bundles, latest header and finalization, proof | ≈ 0.19 MB | ≈ 0.51 MB |

## Test plan (spike S4)

S4 builds the formats on Commonware's deterministic runtime in `sim/`, with 7 and 20 validators, daily epochs compressed in time, and a public node. Byte counts are taken at the wallet's socket.

| Test | What it does | Pass bar | Rules |
| --- | --- | --- | --- |
| T1 Balance from an old checkpoint | Checkpoint 6 days old; 6 epoch changes since then, each changing weights and one key; prove an existing balance and an absent account | Both verify; total bytes received < 1 MB at 20 validators | C2, C3, E1–E4, S1, S2 |
| T2 Old receipt after pruning | Payment at day 0; certificates pruned after 1 hour; at day 6, a phrase-only restore fetches the receipt | Kind-1 proof verifies against the newest header; the old block's finalization is no longer held by any node | H1, RT1–RT6 |
| T3 Forged handoff | Terminal bundles with: wrong committee digest; certificate under weight Q − 1; duplicate signer; signer outside the committee; another chain's ID; another epoch in the round; payload digest of another header; unsorted, duplicate-key or zero-weight committee; wrong activation height; a non-terminal header carrying `next_committee` | Every case rejected, and the stored state is unchanged | E1–E3, B1 |
| T4 Stale checkpoint | (a) A checkpoint older than the window; (b) one lower than the stored checkpoint; (c) two for one epoch with different digests; (d) one conflicting with a verified terminal header; (e) one signed by a revoked key | a, b, e refused; c, d raise the trust alarm | C2–C5, A3, A4 |
| T5 Trust updates | Every A3 condition; R revocation then a B update; a newer binary | As A3–A6 | A3–A6 |
| T6 Freshness and clock | Headers 59 s and 61 s old; a clock 3 min behind | P2 screens | P2 |
| T7 Crash and corruption | Crash at every sync of catch-up and of proof saving; flip one byte of the trust state and of a trust-log record | Resumes at the last durable step; corruption stops with the file named | E4, H2, Failure handling |

Fuzzing covers every decoder in B1. Vectors are published under `crates/wallet/vectors/`.

## Notes for other specs

- **Protocol:** the HeaderV1 prefix and the block digest; the committee record; genesis commits epoch 0's committee in `next_committee`.
- **Consensus:** the finalize payload is the 100-byte coding commitment, not a 32-byte digest (the signer spec's "Signed subject" says 32 bytes; correct it there). The wallet uses Patch 2's verifier unchanged.
- **Execution:** state scheme 1; the provisional receipt; `receipts_root` and `history_root` are computed by every validator from M2.
- **Staking (M3):** the committee order and the canonicality checks of E3; the epocher; evidence for conflicting finalizations in different views (open question 1).
- **Crypto:** the roles `checkpoint`, `trust-update`, `release-genesis` and `release-binary`.

## Open questions

1. **Fork evidence across views.** The signer spec's D4 covers conflicts within one view. The trust window assumes that a bonded committee finalizing a conflicting block is slashable, which also needs evidence for two finalizations of different blocks at one height in different views. The staking spec defines it, or the owner accepts the gap. (Owner, M3.)
2. **A native Windows wallet.** QMDB's proof verifiers are compiled only with `std` (CW `storage/src/lib.rs:19-35`), which pulls in `commonware-runtime`, and `commonware-consensus` depends on runtime and storage unconditionally (CW `consensus/Cargo.toml:41-42`). The tokio storage backend does not build on Windows (decision 0008). Options: ask upstream to expose verification without `std`, or run the wallet under WSL2 until then. Reimplementing the verifiers is ruled out. (Owner.)
3. **Constants.** E = 12 h, K = 2 h, F = 60 s, a checkpoint every 72 h naming a header at most 6 h old, and at most 64 catch-up epochs per run. These are testnet defaults that S4 tunes. (Owner.)
4. **Epoch length.** Commonware's `Epocher` needs each epoch's last height to be computable (CW `consensus/src/types.rs:754-778`). A "daily" epoch must therefore be a fixed height count or a custom epocher, and catch-up costs one bundle per epoch. (Staking spec, M3; design open question 6.)
5. **History completeness.** A node can omit receipts. The balance is still authoritative. A per-account receipt commitment could close this later. (Owner.)
6. **Account value size.** Stored keys make a sender's balance proof about 1.4 KB larger. The execution spec may commit keys separately. (Execution spec.)

## Changelog

- 2026-12-08: first draft. Owner decisions while drafting: `history_root` as a Commonware MMR in the header (decision 0011); trust updates with R's pre-signed self-revocation (decision 0012); the wallet build staged across M2–M5 with all formats fixed now (decision 0015). Recorded with them: the trust window (decision 0013) and state scheme 1 (decision 0014).
