# Spec: wallet trust

Status: draft (revised after Codex round 1)
Owner approval: pending
Scheduling: the trust-window, checkpoint and trust-update parts are opt-in and deferred past M5 (decision 0055).

## Purpose

The CLI wallet shows a balance or a payment as verified only after it has checked the data itself. It trusts the validators' finality certificates and three owner-held offline keys, and nothing else: no public node and no server. This spec fixes the formats and rules behind that:
- the trust anchors and how they are revoked;
- the single rule by which the wallet accepts a new anchor, used by both catch-up and checkpoints;
- checkpoints and how long an anchor stays usable;
- the terminal epoch header that hands trust from one validator set to the next;
- the wallet's three promises (authenticity, freshness, history) and what the CLI shows when one fails;
- the proofs a public node serves, the proof the wallet saves, and the wallet's single durable commit point;
- what validators keep so that proofs stay available.

## Scope

**Covers:** the items in Purpose, their byte layouts, the sizes at 7 and 20 validators, and the S4 test plan.

**Does not cover (owned elsewhere):**
- the Patch 2 certificate format, the quorum rule and the composite verifier (consensus and crypto specs). The wallet uses the same verifier as validators;
- how the committee is chosen, the exact epoch length, slashing evidence and the accountability invariant (staking spec, M3);
- the transaction envelope and any header fields beyond those defined here (protocol spec);
- the account value encoding and execution (execution spec);
- signed releases and the updater (M4).

**Not built:**
- coordinated restart (M4; placeholder below, decision 0007);
- archive nodes;
- a native Windows wallet. On Windows the wallet runs under WSL2 until upstream splits QMDB proof verification from the runtime (decision 0019, upstream issue draft 4);
- proof that a node returned *every* receipt for an account (H5 warns when the receipts the wallet holds don't add up).

## Build order

All formats are fixed now, because validators write them into headers and storage from the first block. The wallet's use of them is staged (decisions 0018, which supersedes 0015, and 0025):

| Milestone | Wallet builds | Validators and nodes build |
| --- | --- | --- |
| M2 | Anchor acceptance under the fixed genesis committee (E1, E2, E4); balance and absence proofs (S1, S2); **recent receipt proofs** (H1 kind 0, H2, H3); the commit point (W1–W3); all three promises (P1–P3) for recent payments; chain-ID refusal (X1); budgets (B1, B2) | Every header field; the state commitment and its canonical order (S3); recent receipt serving (RT0) |
| M3 | Epoch handoff and catch-up (E3, E5). Checkpoint adoption and the trust window (C0–C6) together with trust updates and revocation (A3–A6), so no wallet depends on a checkpoint before it can process a revocation; both gated on the staking spec's accountability invariant (C0), including F2 (decision 0025) | Terminal headers with committee records; checkpoint issuance once C0 holds; release-key tooling for trust updates |
| M4 | Nothing new in the wallet's trust rules; signed releases and coordinated restart (X2) | Signed releases |
| M4–M5 | Old receipt proofs through `history_root` (H1 kind 1); 7-day history and phrase restore (RT6); the receipt-sum warning over older history (H5) | 7-day retention and serving (RT1–RT5) |

M1 PR 9 builds the M2 wallet column for the local devnet only, under its single epoch (X1a–X1e; decision 0054).

In every milestone, "Sent ✓" and "Received ✓" mean a verified receipt (H2). A sender's nonce advancing alone is shown as "Nonce advanced; payment unconfirmed", never as verified (H3). Spike S4 tests every format before M1 (Test plan).

## Definitions

- **CW `path:line`**: a location in `commonwarexyz/monorepo` at `2a4fd93` (tag v2026.11.0).
- **Composite**: the RFC 10073 MLDSA44-Ed25519-SHA512 signature, suite `0x0001`. Public key 1,344 bytes (1,312 ‖ 32); signature 2,484 bytes (2,420 ‖ 64).
- **SLH-DSA**: standalone SLH-DSA-SHA2-128s (FIPS 205, pure mode with context). Public key 32 bytes; signature 7,856 bytes.
- **H(tag, x)**: `SHA-256(tag ‖ x)`, where `tag` is ASCII without a terminator.
- **Block digest**: `H("KESTREL-BLOCK", header_bytes)`. Commonware's coding commitment carries it in its first 32 bytes (CW `consensus/src/types.rs:963-979`, `1021-1024`).
- **Certified time**: a header's `timestamp_ms`, set by the proposer and bounded by voters (design, Transaction format).
- **L**: the epoch length in blocks, fixed in genesis and pinned by the binary. Epochs use Commonware's `FixedEpocher`: epoch(h) = ⌊h / L⌋, first(e) = e·L, last(e) = (e+1)·L − 1 (CW `consensus/src/types.rs:780-835`). From M3, L is about one day of blocks; the exact number is set in M3. M2 runs a single epoch: its genesis sets L = 2⁶³.
- **Committee**: an epoch's ordered composite keys with integer weights. W is the total weight; Q = ⌊2W/3⌋ + 1.
- **Finalization**: Commonware's `Proposal` ‖ certificate (CW `consensus/src/simplex/types.rs:1496-1501`, `1591-1596`), with Patch 2's certificate.
- **Terminal header**: the header at height last(e) of epoch e. It commits the committee of e + 1.
- **Anchor state**: the wallet's latest accepted header A, the committee K for epoch k that verifies the next header, and A's `origin`.
- **Origin**: zero if the anchor's trust starts at the pinned genesis or the binary's pinned checkpoint. Otherwise, the SHA-256 fingerprint of the checkpoint key that signed the adopted checkpoint the anchor descends from.
- **Usable anchor**: one that is not suspended (A4) and, from M3, is within the window (C3), judged with a fresh read of the local clock each time (E6).
- **Recorded checkpoint**: the highest validly signed checkpoint that passed the conflict check. It is used only for conflict checks and the monotonic filter, never for output.
- **Adopted checkpoint**: a checkpoint that became the anchor through E4 (C2 step 5).
- **Release key R, backup key B, checkpoint key C**: the owner's three offline SLH-DSA keys.

## State and formats

All integers are big-endian unless they are Commonware varints. Every decoder rejects trailing bytes, and any input over its bound (B1) before allocating.

### Offline-key signature context

The signer spec's SLH-DSA context layout (`docs/spec/signer.md`, Context for authority signatures):

```
ctx = "KESTREL" ‖ layout u8 = 0x01 ‖ protocol_ver u16 = 0x0001 ‖ role_len u8 ‖ role ‖ chain_id [32]
```

| Role | Signer | chain_id | ctx length | Built |
| --- | --- | --- | --- | --- |
| `checkpoint` | C | The chain the checkpoint is for | 53 | M3 |
| `trust-update` | R, or B after R is revoked | 32 zero bytes: an update applies to the whole network, across testnet resets | 55 | M3 (decision 0025) |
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
| 41 | 8 | `epoch` | Must equal ⌊height / L⌋ (E1) |
| 49 | 8 | `timestamp_ms` | Certified time, milliseconds since the Unix epoch; greater than the parent's |
| 57 | 32 | `parent` | Block digest at `height − 1`; zero for genesis |
| 89 | 32 | `tx_root` | Protocol spec |
| 121 | 32 | `receipts_root` | Commonware BMT root over this block's receipt leaves |
| 153 | 32 | `state_root` | State commitment after this block (scheme 1) |
| 185 | 32 | `history_root` | Commonware MMR root over the block digests of heights `0 … height − 1` (decision 0011) |
| 217 | 32 | `next_committee` | Genesis: H("KESTREL-COMMITTEE", committee record of epoch 0). Terminal header of epoch e: the same over the record of e + 1. Every other header: 32 zero bytes |

Fixed part: 249 bytes.

### Committee record

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `version = 0x01` |
| 1 | 8 | `epoch` |
| 9 | 8 | `activation_height`: first(epoch), or 1 for epoch 0 (genesis is produced by no epoch, CW `consensus/src/types.rs:761-762`) |
| 17 | 2 | `count`, 1 ≤ count ≤ 128 |
| 19 | 1,354 × count | members, each `suite u16 = 0x0001 ‖ public key [1,344] ‖ weight u64` |

Members are in strictly ascending order of their public-key bytes, which is the order of Commonware's sorted, de-duplicated participant `Set` (CW `utils/src/ordered.rs:38-40`, `139-146`; `cryptography/src/certificate.rs:394-395`). A certificate's signer index is a position in this order. Every weight is at least 1, and W fits in a u64. Size: 19 + 1,354 × count bytes (9,497 at 7 members, 27,099 at 20).

### Finalization (as served)

Commonware's encoding (CW `simplex/types.rs:1591-1616`): `Proposal` = epoch varint ‖ view varint ‖ parent view varint ‖ payload (CW `consensus/src/simplex/types.rs:712-720`, encoding at `732-737`). The payload is Commonware's 100-byte coding commitment, `block digest ‖ coding root ‖ context digest ‖ coding config` (CW `consensus/src/types.rs:957-979`), because Kestrel uses coded block spreading. Its decoder rejects malformed fields and non-zero padding (CW `types.rs:1049-1065`, `1120-1144`). Patch 2's certificate follows.

### State proof

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `format = 0x01` |
| 1 | 2 | `scheme = 0x0001` |
| 3 | 1 | `kind`: 0 present, 1 absent |
| 4 | 32 | `account`: the 32-byte address hash (crypto spec, Addresses) |
| 36 | 32 | `qmdb_root` |
| 68 | 4 | `body_len` (B1) |
| 72 | body_len | kind 0: `value_len u32 ‖ value ‖ KeyValueProof`; kind 1: `ExclusionProof` |

The proofs are Commonware's `current::ordered` codec encodings (CW `storage/src/qmdb/current/ordered/proof.rs:46-52`, `75-80`, `127-137`, `167-190`), not QMDB's disk layout.

**Scheme 1** (decision 0014): `state_root = H("KESTREL-STATE", scheme u16 ‖ qmdb_root)`, where `qmdb_root` is the root of a QMDB `current::ordered` database with:
- the MMR family and SHA-256, with QMDB's own root bagging (`BackwardFold`, fixed by QMDB: CW `storage/src/qmdb/mod.rs:252-258`; storage spec);
- 32-byte bitmap chunks;
- key = the account's balance-leaf key, `H("KESTREL-BALANCE", account hash)`, never the account hash itself (execution spec A2);
- value = the execution spec's account encoding;
- the canonical operation order of S3.

S4 confirms these parameters, and root equivalence (T9), before approval. A QMDB change that alters roots becomes scheme 2, activated at a height.

### Receipt (provisional; the execution spec adopts or supersedes it)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `version = 0x01` |
| 1 | 32 | `tx_id`: the transaction's message hash, never its signature bytes |
| 33 | 1 | `status`: 0 applied, otherwise a failure code |
| 34 | 2 | `tx_type` |
| 36 | 32 | `sender`: the 32-byte address hash |
| 68 | 8 | `sender_nonce` |
| 76 | 8 | `fee_paid` |
| 84 | 32 | `recipient`; zero if none |
| 116 | 8 | `amount`; zero if none |
| 124 | 8 | `reference`; zero if none |

132 bytes. Leaf digest `H("KESTREL-RECEIPT", receipt)`.

`receipts_root` is the Commonware BMT root over the leaf digests in transaction order, `H(leaf_count ‖ tree_root)` with position-hashed leaves (CW `storage/src/bmt/mod.rs:1-15`, `104-113`). An empty block uses the BMT root of zero leaves (CW `bmt/mod.rs:116-121`).

### Receipt proof

| Field | Size |
| --- | --- |
| `format = 0x01` | 1 |
| `receipt` | 132 |
| `index u32` | 4 |
| `bmt_leaf_count u32` ‖ `n u8` (≤ 32, the BMT's `MAX_LEVELS`, CW `bmt/mod.rs:59-62`) ‖ n × 32 siblings | 5 + 32n |
| `header_len u16` ‖ `header` | 2 + ≤ 1,024 |
| `anchor_kind u8`: 0 = the header is itself an anchor; 1 = through history | 1 |
| kind 1 only: `anchor_digest [32]` ‖ `mmr_leaves u64` ‖ `m u8` (≤ 122) ‖ m × 32 digests | 41 + 32m |

A served receipt proof comes with an **anchor bundle** (the anchor header, its finalization and, for a terminal header, its committee record; Proof request and reply) unless the request named that anchor as held. A **saved proof** is the receipt proof alone. Its anchor is stored as an object (W1).

### Proof request and reply (frames; draft, owner approval pending)

A wallet asks a node for one proof per request frame, on the node's proof channel (CW authenticated p2p, handshake spec S3). The node answers the sending peer with one reply frame (storage spec P2–P5). Integers are big-endian. Decoding is exact: no trailing bytes and no unknown values.

**Request** (wallet to node; at most 128 bytes, B1):

| Field | Size |
| --- | --- |
| `version = 0x01` | 1 |
| `id u32`, chosen by the wallet and echoed in the reply | 4 |
| `held [32]`: the digest of the anchor the wallet asks the node to use without resending it, or 32 zero bytes for none | 32 |
| `kind u8`: 0 state proof, 1 receipt proof | 1 |
| kind 0: `account [32]` | 32 |
| kind 1: `height u64` ‖ `index u32` | 12 |

A request is exactly 70 bytes (kind 0) or 50 bytes (kind 1). The node's answers:

| Request | Answer |
| --- | --- |
| A frame shorter than 5 bytes, or whose version is not 0x01 | Dropped unanswered: there is no `id` to answer with |
| Any other malformed frame (a wrong length for its kind, or an unknown kind) | `invalid`, with its `id`, before any lookup (storage P2) |
| A receipt height outside [b, tip] | `expired`, before any lookup (storage P2) |
| An `index` at or past the block's receipt count | `invalid`, from inside the job |
| A block pruned after admission | `expired`, from inside the job (storage P4) |

**Reply** (node to wallet; at most `REPLY_MAX` = 524,288 bytes, B1):

| Field | Size |
| --- | --- |
| `version = 0x01` | 1 |
| `id u32`: the request's | 4 |
| `status u8`: 0 proof, 1 invalid, 2 expired, 3 busy | 1 |
| status 0 only: `proof_len u32` ‖ proof: a state proof (kind 0, at most 72 + 16,384 bytes) or a receipt proof (kind 1, at most 8,192 bytes), as the request asked | 4 + ≤ 16,456 |
| status 0 only: `bundle u8`: 0 omitted, 1 present | 1 |
| bundle present: `header_len u16` ‖ the anchor header | 2 + ≤ 1,024 |
| bundle present: `committee u8`: 1 when the anchor is a terminal header, else 0 ‖ when 1, `committee_len u32` ‖ the committee record it hands over to (E3) | 1 + 4 + ≤ 19 + 1,354 × 127 |
| bundle present: the anchor's finalization, to the end of the frame | ≤ `Finalization::max_encode_size(127)` = 130 + 8 + 16 + 5 + 2,484 × 127 = 315,627 |

- **Statuses 1–3:** a reply with status 1–3 is exactly 6 bytes.
- **The cap.** `REPLY_MAX` is one fixed bound (owner, 2026-12-12). It is the largest reply for the largest committee (127 members, consensus spec) with the largest proof, 505,102 bytes, rounded up to 512 KiB.
- **Network message limit.** CW's network message limit is a single setting, so it must be at least the largest message of any kind: consensus, block spreading, sync and proof replies.
- **Anchor.** The proof's anchor is the header the job copied at the node's published tip (storage P4). For a kind-0 receipt proof, that is the proved block's own header.
- **Bundle omission.** The node leaves the bundle out only when the request's nonzero `held` equals the digest of the anchor that proof uses. Otherwise it always sends the bundle.
- **Committee record.** A terminal anchor's bundle carries its committee record, because E4 step 4 requires it. An anchor in an epoch past the wallet's k is reached through catch-up first (E5).
- **Wallet checks, before anything is shown:**
  1. **Size.** The reply's total size is at most `REPLY_MAX`, checked before any decoding. Each length field is checked against its bound before its bytes are read. The finalization's remainder is checked against `Finalization::max_encode_size` for the verifying committee before the certificate is decoded.
  2. **Matching.** A reply is matched to an outstanding request by the authenticated peer it came from and its `id`. A reply for no outstanding (peer, `id`) is dropped: another peer's, a duplicate, or one arriving after its request completed or timed out. Its bytes still count against the budget (B2). An `id` is not reused within a command.
  3. **The proof must answer exactly what was asked** (owner, 2026-12-12):
     - a state proof must be for the requested account (S1);
     - a receipt proof must be for the requested height and receipt index (`ReceiptProof::verify(anchor, height, index)`, H1).

     A proof of the other kind, or for another account, block or index, is rejected.
  4. **Omitted bundle.** It is accepted only if the request named a nonzero `held`. The proof is then verified against that anchor, which must still be the wallet's accepted and usable anchor (E4, E6). Otherwise the reply is rejected.
  5. **Present bundle.** Its header and finalization (and committee record, when terminal) go through E4 like any candidate anchor before the proof is verified against it.
  6. **Rejections.** A rejected reply, `invalid`, `busy` and `expired` end the attempt with this node, and the wallet tries the next one (P1, B2).
- Proved by:
  - vectors `vectors/proof-frames.json`: each request kind, each status, a bundle present and omitted, and a terminal anchor with its committee record;
  - fuzz targets `fuzz_proof_request` (the node's decoder) and `fuzz_proof_reply` (the wallet's), each checking that decoding and re-encoding give the same bytes;
  - `kestrel-node` tests `invalid_request_rejected_before_queue`, `short_or_foreign_frame_dropped` and `bundle_omitted_only_for_named_anchor`;
  - `kestrel-wallet` tests:
    - `receipt_proof_for_other_index_rejected`, `state_proof_for_other_account_rejected` and `reply_of_other_kind_rejected`;
    - `reply_from_other_peer_or_unknown_id_dropped` and `duplicate_and_late_replies_dropped`;
    - `omitted_bundle_needs_named_usable_anchor` and `reply_over_cap_rejected_before_decoding`.

### Checkpoint

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `format = 0x01` |
| 1 | 8 | `epoch`: the epoch whose terminal header this is |
| 9 | 8 | `height` = last(epoch) |
| 17 | 32 | `block_digest` |
| 49 | 8 | `timestamp_ms`: that header's certified time |

57 bytes, followed by C's SLH-DSA signature under `ctx(checkpoint, chain_id)`: 7,913 bytes in total.

### Trust update (format from decision 0012; effects in decision 0020)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `format = 0x01` |
| 1 | 8 | `seq u64` |
| 9 | 1 | `action`: 1 set checkpoint key; 2 revoke release key |
| 10 | 2 | `key_len`: 32, or 0 for "no checkpoint key"; always 0 for action 2 |
| 12 | key_len | new SLH-DSA checkpoint public key |

It is followed by an SLH-DSA signature under `ctx(trust-update, 0³²)`: at most 7,900 bytes in total.

### What the binary pins

- the network name;
- `generation u32` and `pinned_seq`, which order binary pins against stored state (A5);
- R, B and C public keys;
- `chain_id`, L, the genesis header and the committee record of epoch 0;
- from M3, the latest checkpoint at build time;
- the list of public nodes (at most 8).

A devnet build pins none of these; it takes its chain from the machine's current devnet (X1a–X1e).

### Wallet storage (W1)

- **Commonware `Metadata` partition `wallet-trust`.** It keeps two checksummed copies and writes the older one on each sync (CW `storage/src/metadata/mod.rs:23-30`). Keys:
  - 1, network state: `generation`, `seq`, `authority` (R or B), `checkpoint_key` and the `seq` that installed it, and the revoked key set. It survives chain resets;
  - 2, chain state for the pinned `chain_id`: the anchor state (A's digest, K's digest, k, `origin`, suspended flag), the recorded checkpoint, the adopted checkpoint (if any), and the latest verified balance per account (H5);
  - 3, the object index: the list of (kind, SHA-256 digest, origin) of every committed object, in journal order, each digest once.
- **Objects**: anchor bundles (the header, then its finalization), committee records, checkpoints and saved proofs, in a Commonware contiguous variable journal, partition `wallet-objects`. Object i of the index is at journal position i.
- Any other Metadata key is corruption (W3).
- **On the devnet** (X1c) only keys 2 and 3 exist. Key 2 is exactly 186 bytes: `chain_id`, A's digest, K's digest, k (u64), `origin` and the suspended flag (zero under M2's one committee), the anchor bundle's digest (zero for the genesis anchor), then a flag and an optional (height, balance) pair (both u64, zero when absent). Key 3 is a u32 count, at most 4,096, then each entry as kind (1 anchor, 2 proof) ‖ digest ‖ zero origin. An object is at most `REPLY_MAX` bytes.

## Rules

### Anchor acceptance (E)

E1. **Canonical header shape.** A header is well-formed only if all of these hold:
- `version = 1`, the pinned `chain_id`, and length ≤ 1,024;
- `epoch = ⌊height / L⌋` (canonical epoch mapping);
- `next_committee` is non-zero exactly when `height = 0` or `height = last(epoch)` (terminal boundary).
- Proved by: vectors `wallet/vectors/header-shape-*.json` (wrong epoch, non-terminal header with a committee, terminal header without one, other chain).

E2. **Finalization evidence.** A finalization F is evidence for header H under committee K of epoch k only if all of these hold:
- `H.epoch = k` and `F.proposal.round.epoch = k`. The wallet's own E1 check ties `H.epoch` to the height. Validators enforce the same mapping through Commonware's marshal (CW `consensus/src/marshal/application/validation.rs:83-91`, used at `marshal/coding/validation.rs:94`), but the wallet does not rely on that;
- the payload decodes as a coding commitment whose block digest equals H's;
- the certificate verifies with Patch 2's verifier, called through `Finalization::verify` (CW `simplex/types.rs:1551-1568`) and Commonware's `Verifier::verify_certificate` interface (CW `cryptography/src/certificate.rs:259-273`). The finalize subject is under the chain's namespace and `_FINALIZE` (CW `consensus/src/simplex/scheme/mod.rs:145-175`). The signers must be distinct members of K whose weights sum to at least Q. Commonware's interface does not guarantee this weighted check: Patch 2 must implement it, and the consensus spec proves it (vectors `finalization-reject-weight-*.json`).
- Proved by: vectors `wallet/vectors/finalization-reject-*.json`, one per condition.

E3. **Committee handoff.** A genesis or terminal header H hands over to committee record R only if all of these hold:
- `H("KESTREL-COMMITTEE", R) = H.next_committee`;
- for genesis: `R.epoch = 0` and `R.activation_height = 1`. For a terminal header: `R.epoch = H.epoch + 1` and `R.activation_height = H.height + 1 = first(R.epoch)`;
- R is canonical: ascending unique keys, suite `0x0001` with canonical keys (crypto spec), weights ≥ 1, W ≤ u64, and 1 ≤ count ≤ 128.
- Proved by: vectors `handoff-valid.json` and `handoff-reject-*.json`.

E4. **The acceptance predicate.** Catch-up, the latest-header query and checkpoint adoption all go through this one rule. Given anchor state (A, K, k, origin), a candidate header H with evidence is accepted only if all of these hold:
0. **Usability, rechecked now:** for finalization evidence, the current anchor is usable (E6). Checkpoint evidence exists for an unusable anchor (C4), but the checkpoint itself must be within the window: `now < checkpoint.timestamp_ms + Window` (C3).
1. H passes E1.
2. **Monotonic:** `H.height > A.height` and `H.timestamp_ms > A.timestamp_ms`. A candidate at `A.height` with a different digest raises the trust alarm (C5). One with the same digest is a no-op. A lower one is refused, and its node is treated as behind.
3. **Evidence:**
   - a finalization passing E2 under K, which requires `H.epoch = k`;
   - or a checkpoint, accepted only under C4 and within the window (step 0), that names H, passes C2 steps 1–3, and has a terminal H.
4. If H is genesis or terminal, its committee record passes E3.

On acceptance, in one commit (W2):
- A becomes H;
- if H is terminal, K becomes R and k becomes `H.epoch + 1`;
- `origin` is kept for finalization evidence, or set to the signing checkpoint key's fingerprint for checkpoint evidence.
- Proved by: T3, T4, T12; `kestrel-wallet` tests `accept_rejects_lower_height`, `accept_same_height_other_digest_alarms`, `accept_requires_epoch_of_committee`, `stale_checkpoint_not_adopted_when_anchor_expired`.

E5. **Catch-up** (M3). From a usable anchor:
1. Fetch the latest finalized header and its finalization.
2. While its epoch is greater than k, and the anchor is still usable (E4 step 0, rechecked before every bundle), fetch the bundle for epoch k: the terminal header at last(k), its finalization, and the committee record of k + 1. Accept it with E4. One bundle per epoch; no block between terminal headers is fetched.
3. Accept the latest header with E4.

A failure leaves the committed state at the last accepted step. At most 64 bundles per run (B2).
- Proved by: `sim::wallet::catch_up_one_bundle_per_epoch` (asserts the request count), `kestrel-wallet` test `catch_up_crash_resumes_from_last_epoch`.

E6. **Recheck before output.** Before every trust transition (E4) and before any verified current-state output (a balance, an absence, a freshness mark, or a ✓), the wallet reads the clock again and rechecks that the anchor it rests on is usable. If the anchor expired or was suspended during the command, the output is withheld and C4 or C6 applies. A command never shows verified output on usability it checked only at its start.
- Proved by: T12; `kestrel-wallet` test `anchor_expires_mid_command`.

### Trust anchors (A)

A1. The wallet trusts exactly:
- committees reached from the pinned genesis or an adopted checkpoint through E4;
- C for checkpoints (C2);
- the release authority for trust updates (A3).

A public node's word is never trusted. Under `--trust-node`, every value is labelled unverified.
- Proved by: `kestrel-wallet` test `trust_node_output_is_labelled`; T3 and T4.

A2. Each offline key signs only under its own role. A signature under one role never verifies under another, nor under the signer spec's `authority-rotate`.
- Proved by: crypto vector `context-separation.json`, extended with the four roles here.

A3. A trust update is valid only if all of these hold:
- `seq` is greater than the stored `seq`;
- action 1 is signed by the current authority, with `seq < 2⁶³` when the authority is R and `seq > 2⁶³` when it is B;
- action 2 has `seq = 2⁶³` exactly, `key_len = 0`, and is signed by R while R is the authority;
- the encoding is canonical.
- Proved by: vectors `wallet/vectors/trust-update-*.json` (each condition, plus B signing before R is revoked).

A4. **Effects of an accepted update:**
- **Action 1** sets `checkpoint_key`. If it replaces an existing key, the old key is revoked for this purpose: the old key joins the revoked set and its trust is suspended, as below.
- **Action 2** (R revoked): the authority becomes B, R joins the revoked set, and `checkpoint_key` is cleared until B sets one. The cleared key's trust is suspended, as below.
- **Suspension**, whenever a checkpoint key is replaced or cleared:
  1. every anchor whose `origin` is the old key's fingerprint is **suspended**. Anchors with origin zero (rooted in the binary) are unaffected;
  2. the anchor state falls back to the highest held anchor that is not suspended, or to the binary's pins;
  3. suspended anchors are left out of E4's monotonic check and C2's conflict check, so a forged chain cannot block the real one;
  4. if the fallback anchor is not usable, the wallet gives no verified output until a checkpoint signed by the current key is adopted through E4;
  5. saved proofs whose anchor was suspended keep their record and are shown "verified before a trust-key change; not rechecked".
- **Durability:** the commit is a revocation commit (W2), so both Metadata copies hold it.

R signs its own revocation when it is created, and the owner stores it offline (decision 0020, which supersedes 0017).
- Proved by: `kestrel-wallet` tests `revocation_clears_checkpoint_key`, `revocation_suspends_anchors_of_cleared_key`, `replacing_checkpoint_key_suspends_its_anchors`, `binary_rooted_anchor_unaffected`, `revoked_release_key_ignored`.

A5. **Binary precedence.** The network state survives chain resets (X1). On start, the binary's pins replace the stored network state only if both hold:
- (`generation`, `pinned_seq`) is greater than the stored pair (compared lexicographically);
- none of the binary's pinned keys is in the stored revoked set.

A binary that pins a revoked key as its authority gets no verified output: `This kestrel build trusts a revoked release key. Install a newer release.` A new `generation` is how the owner re-keys after B is used.
- Proved by: `kestrel-wallet` tests `newer_generation_pins_win`, `older_binary_keeps_stored_state`, `binary_with_revoked_key_refused`, `revocation_survives_chain_reset`.

A6. Public nodes serve at most two trust updates: R's revocation, if one exists, and the latest action 1. The wallet applies them in `seq` order.
- Proved by: `kestrel-wallet` test `applies_revocation_then_backup_update`.

### Checkpoints and the trust window (C, M3)

C0. **Gate.** The trust window, checkpoint issuance and checkpoint adoption are enabled only after the staking spec states and proves this **accountability invariant**, and the owner approves it:
- **fork evidence:** any two finalizations of different blocks at one height, in the same view or different views, yield on-chain-verifiable evidence that slashes more than one-third of the committee's weight (open finding F2);
- **inclusion:** valid evidence submitted to honest validators is finalized within E;
- **historical liability:** stake frozen in epoch e stays slashable for offences in e until at least U after the certified time of e's terminal header, through unbonding and redelegation.

Before C0 holds, no checkpoints exist, and M2 anchors never expire, because M2's committee is fixed and nothing unbonds.
- Proved by: staking-spec proof and model cases (M3), including `cross_view_fork_slashable`, `evidence_included_within_e` and `liability_outlives_unbonding`; `kestrel-wallet` test `checkpoints_disabled_until_gate`.

C1. Once C0 holds, the owner signs a checkpoint with C at least every 72 h. It names the newest terminal header finalized at signing time, whose certified time must be at most 6 h old. Epochs strictly increase across checkpoints. Public nodes serve the latest, and every release pins one.
- Proved by: checkpoint tool test `refuses_old_or_non_terminal_header`.

C2. **Handling a received checkpoint**, in this order:
1. Verify the signature under the current `checkpoint_key`. A failure discards the checkpoint.
2. **Conflict check:** compare it with the recorded checkpoint, the adopted checkpoint and any terminal anchor held for the same epoch, except suspended ones (A4). A different digest raises the trust alarm (C5), whatever the heights.
3. **Monotonic filter:** an epoch at or below the recorded checkpoint's is ignored.
4. **Record** it as the recorded checkpoint (W2). Recording grants no trust.
5. **Adopt** it only if all of these hold:
   - C4 allows it: there is no usable anchor;
   - it is within the window: `now < timestamp_ms + Window` (C3);
   - E4 accepts its header, which must hash to `block_digest` and match `epoch`, `height` and `timestamp_ms`.

   It then becomes the adopted checkpoint and the anchor.
- Proved by: T4, T12; vectors `wallet/vectors/checkpoint-*.json`.

C3. **Window.** An anchor with certified time T is usable only while `now < T + Window`, where Window = U − E − K − J = 168 h − 12 h − 2 h − 1 h = **153 h**:
- U: unbonding (7 days);
- E: evidence inclusion (C0);
- K: the wallet's clock error;
- J: validator timestamp error. A validator's application verification, which gates its certification and finalize vote, accepts a block at most 1 s ahead of its own clock, which are within 500 ms of true time, and J adds a generous margin around that. A certified time may lag true time (execution BV2 has no lower bound); a lag only shortens the window.

The window is valid only under C0. The constants are testnet defaults (decision 0016, which supersedes 0013).
- Proved by: `kestrel-wallet` tests `anchor_usable_until_window`, `anchor_refused_after_window`.

C4. **Precedence.** A usable anchor is never overridden. A checkpoint is adopted only when there is no usable anchor (none yet, expired under C3, or suspended under A4), and only if the checkpoint is itself within the window (C2 step 5). A checkpoint outside the window is recorded at most, never adopted, and C6 applies. When catch-up data is unavailable, the wallet keeps its anchor and reports it, without jumping through a checkpoint: `Cannot catch up: no node served the handoff for epoch 41. Nothing shown as verified; try again later.`
- Proved by: `kestrel-wallet` tests `usable_anchor_never_overridden`, `missing_handoff_reported_not_jumped`.

C5. **Trust alarm.** It is raised by a conflicting checkpoint (C2 step 2) or by a second digest at an anchor's height (E4 step 2). The wallet commits nothing new, and stops every verified command with `TRUST ALARM: the chain data for epoch 41 conflicts with what this wallet verified. Do not send. Report this to the Kestrel maintainers.`
- Proved by: T4 (cases c, d, f).

C6. When no usable anchor exists and no checkpoint can be adopted: `Cannot verify: this wallet last verified the chain 9 days ago, longer than its 6-day trust window. Update kestrel, or run kestrel checkpoint import <file>.` `kestrel checkpoint import` applies C2 to a checkpoint from a file.
- Proved by: CLI snapshot test `trust_expired_screen`.

### Balance and absence proofs (S)

S1. A balance is the value in a kind-0 state proof for the account, verified against the `state_root` of a header accepted by E4:
- `state_root = H("KESTREL-STATE", scheme ‖ qmdb_root)` with `scheme = 1`;
- `KeyValueProof::verify(key, value, qmdb_root)` holds (CW `qmdb/current/ordered/proof.rs:59-75`).

In both proof kinds, `key` is the account's tagged balance-leaf key (scheme 1), which the wallet derives from the account hash.

An account that does not exist is shown as zero only through a kind-1 proof, `ExclusionProof::verify(key, qmdb_root)` (CW `proof.rs:148-164`; generated at CW `current/ordered/db.rs:134-165`), including the empty-database `Commit` variant.
- Proved by: vectors `wallet/vectors/state-proof-*.json` (present, absent between neighbours, absent in an empty database, wrong scheme, wrong root, wrong key, tampered value); unit test `untagged_key_is_refused`; T1.

S2. Nodes serve a state proof only against the state of a finalized header, sent with that header and its finalization. A `current` proof is built against the database's present root (CW `qmdb/current/db.rs:400-412`), so no historical state proof is used.
- Proved by: `kestrel-node` test `state_proof_matches_served_header`.

S3. **Canonical operation order.** Each block's state changes are applied to QMDB as exactly one batch:
- each touched state key is staged once, with its final value or a delete;
- the batch is merkleized with the default `merkleize`, which uses `floor::Proportional` (CW `storage/src/qmdb/mod.rs:26-28`);
- there is no commit metadata.

QMDB keeps staged mutations in a key-ordered map (CW `qmdb/any/batch.rs:348-349`), so staging order cannot change the root.
- Proved by: T9 (root equivalence).

### Receipts and history (H)

H1. A receipt proof is valid only if all of these hold:
- the receipt leaf verifies at `index` against `header.receipts_root` with Commonware's BMT verifier (CW `bmt/mod.rs:565-631`);
- the header is covered in one of two ways:
  - **kind 0:** the header is an anchor accepted by E4 (M2 on);
  - **kind 1:** an anchor A accepted by E4 covers it. `mmr_leaves = A.height`, `inactive_peaks = 0`, and `Proof::verify_element_inclusion(Standard<Sha256>(ForwardFold), loc = header.height, element = block digest, root = A.history_root)` holds (CW `storage/src/merkle/proof.rs:59-68`, `138-152`; leaf hashing CW `merkle/hasher.rs:44-47`). Built in M4–M5.
- Proved by: vectors `wallet/vectors/receipt-proof-*.json`; T2, T8.

H2. "Sent ✓" and "Received ✓" have the same conditions on the receipt:
- **Sent ✓:** a valid receipt (H1) for the wallet's own `tx_id`, with `status = 0` and `tx_type` = the type the wallet sent;
- **Received ✓:** a valid receipt naming the account as `recipient`, with `status = 0` and `tx_type` = transfer (protocol spec).

A failed or non-transfer receipt is shown as what it is, never as a ✓ payment. Either is shown only after the saved proof and its anchor are committed (W2). A saved proof re-verifies with no network, from the binary's pins plus the committed objects.
- Proved by: T8, T12; `kestrel-wallet` tests `verified_only_after_commit`, `saved_proof_reverifies_offline`, `failed_or_non_transfer_receipt_not_received`.

H3. A sender's nonce advancing past the payment's nonce in a verified state, without a valid receipt, is shown as `Nonce advanced; payment unconfirmed`. It is never shown as verified.
- Proved by: CLI snapshot test `nonce_only_is_unconfirmed`.

H4. `kestrel history` lists each entry as verified only through H1, and only the receipts that nodes returned. Completeness is not proven.
- Proved by: CLI snapshot test `history_labels`.

H5. **Sum check.** For two verified balances b₁ at height h₁ and b₂ at h₂ > h₁, the wallet sums its verified receipts in (h₁, h₂] that name the account: + amount as recipient, − (amount + fee_paid) as sender. If the sum differs from b₂ − b₁, it shows `History may be incomplete: the listed payments do not add up to the balance change since 14:02.` This needs every balance change to appear in a receipt (Notes for other specs). If that would require receipts for every reward or fee change, the execution spec may drop H5 instead. History then stays unproven complete (H4), with no warning.
- Proved by: `kestrel-wallet` tests `sum_check_warns_on_missing_receipt`, `sum_check_silent_when_complete`.

### The three promises (P)

P1. **Authenticity.** Every value shown as verified comes from E4, S1 or H1. When a check fails, the wallet tries each configured node at most once per command. When every node fails: `Could not verify: every node sent data that failed verification (last: node2.example, invalid finality certificate).`, exit status 2. Nothing unverified is shown, except under `--trust-node`, where values carry `UNVERIFIED`.
- Proved by: CLI snapshot test `all_nodes_fail_screen`; `kestrel-wallet` test `bad_node_skipped`.

P2. **Freshness.** A result is fresh when its header's certified time is within F = 60 s of the local clock. Otherwise the result is shown, marked:
- older: `(stale: newest verified block is 4 min old; the chain may be halted or nodes behind)`;
- newer than the clock by more than F: `(stale: your clock is 3 min behind the chain; check the system time)`.
- Proved by: CLI snapshot tests `stale_old_header`, `stale_clock_behind`.

P3. **History.** A payment shows `Sent, waiting for proof` until H2 holds. After 30 s without a receipt it shows H3's line if the nonce advanced, else `Sent but not yet verified (tx 3f9a…). Run kestrel history to check again.` M1 says `Check kestrel balance before sending again.` instead: `history` re-checks a pending send from M2, with RT0's account index (decision 0054).
- Proved by: CLI snapshot test `sent_not_verified`.

### Retention (RT)

Windows are measured by certified time against the newest finalized header, never by the local clock.

RT0 (M2). Every validator and public node keeps, for the last hour, every block's header, finalization and receipts. Public nodes also keep an index from account to (height, index) of each receipt naming it as sender or recipient. Recent receipt proofs (kind 0) are therefore always available.
- Proved by: `kestrel-node` test `recent_receipt_proof_served`.

RT1 (M4–M5). They keep, for every finalized block from the last 7 days plus 1 hour, the header and its receipts. A node's retention rule keeps at most `SPAN_MAX` = 2²² heights (storage spec R3; owner, 2026-12-12; logically: storage keeps up to one pruning period more, and from M3 up to one archive section beyond that): if the window would hold more, its b is raised so that b … tip is `SPAN_MAX` heights and the node raises an alarm, and a request for a receipt below b may be answered `expired` (P4). Widening RT0's window to RT1's must keep b non-decreasing as the tip grows (storage spec R3).

RT2. They keep the history MMR nodes needed to prove any RT1 block against the current `history_root`: those blocks' nodes plus the pinned nodes of the pruned prefix (CW `storage/src/merkle/mem.rs:27-36`).

RT3. They keep finalizations for 1 hour, and forever for genesis and every terminal header. Committee records are kept forever. Signed blocks are kept for 1 hour (design, Storage).

RT4. Public nodes extend the RT0 account index to the RT1 window.

RT5. A node serves a receipt proof older than 1 hour with `anchor_kind = 1` against its newest finalized header, sent with that header's finalization.
- RT1–RT5 proved by: T2; `kestrel-node` tests `retention_keeps_terminal_finalizations`, `account_index_window`.

RT6. A wallet restored from its phrase alone gets back its balance and the available, individually verified receipts of the last 7 days, not more. The CLI says: `Restored. History before 2026-12-01 is not available from the network.`
- Proved by: `sim::wallet::phrase_restore_gets_seven_days`.

### Wallet storage and the commit point (W)

W1. The layout above: one Commonware `Metadata` partition and one Commonware journal of objects. Commonware makes every file and directory durable.

W2. **Commit point.** Every change to trust state, anchors or saved proofs commits in this order:
1. append each new object to the journal (an object already committed is not appended again), and sync the journal;
2. write the updated Metadata keys, including the new object index;
3. sync the Metadata.

The Metadata sync is the single commit point. Nothing is shown as verified, and no later step starts, until it returns.

**Revocation commits.** A commit that adds or changes a revocation syncs the Metadata a second time, so both copies hold it. That covers R revoked, a checkpoint key replaced or cleared, or a change to the revoked set. Commonware writes each sync to the older copy (CW `storage/src/metadata/mod.rs:23-30`), so after one sync the other copy still lacks the revocation. If the newer copy were later damaged, recovery would load the older one and lose the revocation silently. This reuses the signer spec's K5 step 2. Both copies invalid fails closed (W3).
- Proved by: T7, T12; `kestrel-wallet` test `revocation_survives_newer_copy_corruption`.

W3. **Recovery on start:**
- both Metadata copies invalid is corruption, and the wallet stops (CW `storage/src/metadata/storage.rs:104-112`);
- the journal is opened with at most the index's count of objects (Commonware's `init_at_most`, which durably discards the rest: they were never committed). Fewer objects than the index counts, an object that does not decode or does not hash to its digest, or a stored anchor bundle that E4 does not accept from the genesis anchor, is corruption, and the wallet stops, naming it;
- a store whose commit failed or was cancelled is gone: the command stops, and the next one reopens it;
- a cut during the Metadata sync recovers one complete copy, the old state or the new one (Commonware's two copies).

X1d's reset is the one case that discards committed objects: they are the old chain's.

The wallet never falls back to the pinned state silently. The way out is a phrase restore (RT6).
- Proved by: T7; `kestrel-wallet` tests `uncommitted_object_discarded`, `damaged_object_is_corrupt`, `structural_damage_is_corrupt`, `unexpected_key_is_corrupt`, `stored_anchor_rechecked`, `both_copies_corrupt_stops`.

W4. **Wallet keys at rest** (decision 0054 D-5). The spending phrase's seed and the recovery phrase's (the spending phrase's when there is none) are one 175-byte record, key 1 of Commonware `Metadata` partition `wallet-keys`: `"KESTREL-WALLET"` ‖ version 0x01 ‖ a fresh 16-byte salt ‖ the 128 seed bytes sealed by Commonware's `ChaCha20Poly1305` ‖ its tag, with the first 31 bytes as associated data. The cipher is `Cipher::random` of a transcript (namespace `KESTREL-WALLET-KEYS`) holding crypto K5's key with 210,000 iterations, `PASSPHRASE_ITERATIONS`. The record commits with two syncs, so both Metadata copies hold it and one damaged copy is recovered from the other (as W2's revocation commits). A wallet is never replaced while its record reads. If Commonware's recovery loses the record (a crash between the syncs, then damage to the one copy), the store reads as empty: accepted for M1 (owner, decision 0054), since the phrase restores the same address and no funds are lost. Beside it, key 2 holds the account's 32-byte address hash in clear, put before the same syncs, so `receive`, `balance` and `history` need no passphrase; opening the record checks that the seeds derive that address. With no passphrase (owner, 2026-12-16: a devnet build never asks; a release build accepts an empty one after a warning), the record is version 0x02, sealed the same way under the empty passphrase with `OPEN_ITERATIONS` = 1: anyone who can read it can open it, so only the owner-only directory protects it, but no seed byte sits in a buffer that is not zeroized (crypto Z1). `send` then asks for no passphrase. Another length, magic, version or key, or a missing one, is corruption; a record that does not open, or a passphrase given for an unsealed one, is a wrong passphrase.
- Proved by: `kestrel-wallet` tests `restore_matches_kdf_vector`, `wrong_passphrase_refused`, `tampered_wallet_is_corrupt`, `create_interrupted_leaves_no_wallet`, `create_after_one_sync_opens`, `damaged_copy_recovers_from_other`, `both_copies_damaged_is_corrupt`, `foreign_key_is_corrupt`, `address_reads_without_passphrase`, `no_passphrase_wallet_opens_without_one`, `passphrase_iterations_pinned`, `production_record_uses_pinned_count`, `existing_wallet_kept`.

### Chains and restarts (X)

X1. The chain is the one the binary pins. Any header, finalization or proof with another `chain_id` is refused: `node2.example is on a different chain; skipped.`

A binary that pins a new `chain_id` (a testnet reset) starts:
- a new chain state (Metadata key 2) and a new anchor from its pins;
- keeping the network state (A5), so a revocation stays in force.

The old chain's saved proofs stay readable and are marked "previous chain". Payment requests for the old chain are refused.
- Proved by: `kestrel-wallet` tests `other_chain_refused`, `reset_starts_fresh_chain_state`, `revocation_survives_chain_reset`.

X1a. **The local devnet** (decision 0054 D-4). Only a build with the CLI's `devnet` feature compiles this path: the writer, the reader and the dispatch of `~/.kestrel/devnet`, the line naming the machine's current devnet. Each command reads that line once, at its start, and trusts only that devnet's genesis file, read once: `chain_id`, L, epoch 0's committee and the genesis header are derived from its body as a node derives them (protocol P5). The command's store, every verification and every output are that `chain_id`'s. A devnet holding `init-unfinished` or `import-unfinished` is refused (network D1, D6).
- Proved by: `kestrel-cli` tests `devnet_pins_current_devnet`, `selector_change_mid_command_ignored`, `unfinished_devnet_refused`, `no_feature_ignores_selector` (a build without the feature, with the line present, pins nothing); CI job `release_has_no_devnet` (fails if the release build of `kestrel-cli` resolves the feature, and runs that binary against a populated `~/.kestrel/devnet`, which it neither reads nor writes).

X1b. `devnet.json` and the selector's client key (client 1 when the selector names none; network D6) only choose whom to ask: `--node <i>` names node i; without it, nodes 0 to 7 are tried in order (P1, B2); that key, listed in `devnet.json`, is the wallet's ingress identity (network D1); one not listed there is refused. A node is never trusted (A1), so a mismatch fails the connection or verification, and nothing is shown as verified.
- Proved by: `kestrel-cli` test `devnet_node_list_untrusted` (a `devnet.json` naming another devnet's nodes: nothing verified).

X1c. A devnet build has no network state (W1 key 1): it skips A5 and runs no A3–A6 or C1–C6. E4, and C5's alarm on a second digest at the anchor's height, apply unchanged.
- Proved by: `kestrel-wallet` tests `devnet_starts_without_network_state`, `devnet_same_height_conflict_alarms`.

X1d. A re-initialised devnet, at the same path or another, has a new `chain_id`. The wallet then replaces its chain state (W1 key 2) with the new chain's, from the genesis anchor, and, unlike X1, keeps nothing of the old chain: it commits an empty index (W2), so W3 discards the old chain's objects. That commit precedes any output, which says `The devnet was re-initialised: this is a new chain, and its history starts empty.`
- Proved by: `kestrel-wallet` test `new_chain_starts_fresh_history` (a re-init at the same path, with a cached anchor, balance and receipts: none is shown afterwards).

X1e. A devnet build labels every output, whatever the command's outcome: text on stdout or stderr starts with the header line `◆ Kestrel · DEVNET` (the home screen adds the chain's height and nodes after it) and a blank line (help, parse errors and prompts included); with `--json`, with the line `DEVNET`, and each object has `"network": "DEVNET"`. A wallet command that uses the devnet's chain (`balance`, `send`, `history`, `status` and the home screen, bare `kestrel`) holds an exclusive, non-blocking lock on the devnet's key file of that client (X1b) for its whole run, so a second one, under any `HOME`, is refused; `receive`, `wallet create` and `wallet restore` neither read the chain nor use that key: `Another wallet command is running on this devnet.`
- Proved by: `kestrel-cli` tests `devnet_outputs_labelled` (each command's success and error output, a parse error included), `second_wallet_command_refused` (two processes under different `HOME`s).

X2. **Coordinated restart: specified in M4.** It will use the reserved `release-genesis` role. Until then a halted testnet is reset (X1).

### Bounds and budgets (B)

B1. **Decode bounds**, checked before allocating:

| Input | Bound |
| --- | --- |
| Header | ≤ 1,024 bytes |
| Committee record | ≤ 128 members |
| Finalization | ≤ `Finalization::max_encode_size(count)` for the verifying committee (CW `simplex/types.rs:1504-1508`), which uses Patch 2's `max_certificate_size` (CW `cryptography/src/certificate.rs:367-369`) |
| BMT branch | ≤ 32 siblings, matching `bmt::Proof::max_encode_size(32)` (CW `bmt/mod.rs:557-561`) |
| MMR branch | ≤ 122 digests, matching `merkle::Proof::max_encode_size(122)` (CW `merkle/proof.rs:128-134`, `1253-1256`) |
| State proof body | ≤ 16,384 bytes, decoded with at most 122 digests and a value of at most 4,096 bytes |
| Receipt proof | ≤ 8,192 bytes |
| Proof request frame (wallet to node) | ≤ 128 bytes; a node drops a larger frame before decoding it (storage spec P2) |
| Proof reply frame (node to wallet) | ≤ `REPLY_MAX` = 524,288 bytes, one fixed bound, checked on the whole frame before decoding. CW's network message limit is at least the largest message of any kind |

- Proved by: fuzz targets `fuzz_wallet_header`, `fuzz_committee_record`, `fuzz_finalization`, `fuzz_state_proof`, `fuzz_receipt_proof`, `fuzz_checkpoint`, `fuzz_trust_update`; test `oversized_inputs_rejected_early`.

B2. **Per-command budget** (testnet defaults):
- at most 4 MiB received;
- at most 10,000 composite and 8 SLH-DSA verifications;
- at most 8 nodes, each tried once;
- at most 10 s per request and 60 s per command;
- at most 64 catch-up bundles.

When a budget runs out, the command stops with `Stopped: verification budget exceeded (bytes); nothing shown as verified.`, and committed progress is kept.
- Proved by: `kestrel-wallet` tests `budget_bytes_exceeded`, `budget_verifications_exceeded`, `budget_time_exceeded`.

## Failure handling

| Event | Result |
| --- | --- |
| A proof, certificate or record fails a check | That node is skipped; P1 |
| A node serves a lower header or another chain | E4 step 2, X1 |
| No usable anchor and no adoptable checkpoint | C6 |
| Catch-up data unavailable | C4: reported; the anchor is kept |
| Conflicting checkpoint, or a second digest at an anchor's height | Trust alarm (C5) |
| Metadata or object corruption | The wallet stops (W3) |
| Crash at any point | Recovery returns to the last commit (W2, W3) |
| Oversized input, or budget exhausted | B1, B2 |
| Disk full while committing | No commit, so nothing is shown verified (W2) |

## Security argument

**Assumptions:**
- the binary the user runs is authentic (release signing is M4);
- a devnet build also trusts its user's files: whoever can write `~/.kestrel/devnet` or the devnet directory chooses its chain (X1a);
- B is never compromised, and R's pre-signed revocation survives;
- while a committee's stake is bonded, more than two-thirds of its weight is honest;
- from M3, the accountability invariant C0;
- the wallet's clock is within K of true time, and certified times are at most J ahead of it;
- the Patch 2 verifier, SHA-256, and Commonware's BMT, MMR and QMDB proof verifiers are sound as pinned.

**Argument:**
- **Authenticity:** every committee comes from the pinned genesis or an adopted checkpoint through E3, and every value is bound to a header accepted by E4 (S1, H1). Forging one needs a quorum of a bonded committee, or C at a moment when the wallet has no usable anchor.
- **Long-range forks** (from M3): an anchor is used only within U − E − K − J of its certified time (C3). Under C0, any fork its committee signs in that time is slashable, and the slash lands before that stake is free. Each later committee is introduced by a bonded predecessor.
- **Freshness of trust:** usability is rechecked against a fresh clock read before every transition and every verified output (E6), and a checkpoint is adopted only inside its own window (C2).
- **Monotonicity:** E4 accepts only higher headers. A second digest at a known height alarms. Checkpoints are conflict-checked before lower ones are filtered out (C2). Every step commits durably before the next (W2).
- **A compromised C:** it can mislead only a wallet with no usable anchor, through a checkpoint inside the window, and only until C is replaced. Replacement suspends every anchor rooted in it (A4). A conflict with a held anchor alarms (C5).
- **A compromised R:** it can install an attacker's C (action 1), which misleads wallets with no usable anchor, and it can use up R's sequence range. It cannot sign B's range, and it cannot undo a revocation. Once the revocation reaches a wallet, the checkpoint key is cleared, every anchor rooted in it is suspended, and the wallet falls back to its highest anchor that is not suspended (A4). Both Metadata copies hold the revocation (W2). Binary-rooted anchors are unaffected. A binary pinning the revoked R is refused (A5).
- **History:** a saved proof binds a receipt to a header a verified committee finalized, through the BMT and MMR roots (H1, H2). IDs are message hashes, so malleable signature bytes cannot change a receipt. Omitted receipts show up through H5, but cannot be proven absent.
- **Resources:** every input is bounded before allocation, and every command has byte, verification and time budgets (B1, B2).

## Open findings

**F2: no evidence for forks across views.** The signer spec's D4 table covers conflicts within one view. The trust window (C3) needs evidence that two finalizations of different blocks at one height, possibly in different views, are slashable (C0). The M3 staking spec owns it. It must be closed before M5, and checkpoints and trust updates stay disabled until then (C0, decision 0025).

## Sizes

Equal weights; a certificate carries the minimum quorum of signers (5 of 7, 14 of 20). A full set of signers is the maximum. Rows marked measured are S4's (storage spec, Measurements S4 reports): state proofs are the largest of 1,000 at 10⁶ accounts, and every measured proof verified. The rest follow from the layouts.

| Item | 7 validators | 20 validators |
| --- | --- | --- |
| Committee record (validator set on the device) | 9.5 KB | 27.1 KB |
| Finalization (quorum, measured; maximum) | 12,539 B; 17.5 KB | 34,897 B; 49.8 KB |
| Latest header with its finalization | 12.8 KB | 35.1 KB |
| Catching up one epoch (about one day): terminal header, finalization, committee (measured) | 22,285 B | 62,245 B |
| Balance or absence proof at 10⁶ accounts, measured (keys stored apart from the balance leaf, as proposed to the execution spec; with keys in the leaf) | balance 983 B, absence 2,390 B; balance 2,358 B, absence 2,389 B | same |
| Recent receipt proof, kind 0 (plus the anchor bundle unless held) | ≈ 0.6 KB | same |
| Old receipt proof, kind 1, of the oldest block of 7 days at 4 blocks/s, longest BMT branch, 249-byte header (measured) | 1,619 B (28 MMR digests); at most 2,067 B (42) for an anchor below 2²² blocks. Each doubling of the chain adds at most two digests, and a longer header adds its bytes | same |
| Saved proof | 0.6–2.1 KB, with a 249-byte header and an anchor below 2²² blocks; a longer header or an older anchor adds to the kind-1 end, as above | same |
| Checkpoint; trust update | 7.9 KB; ≤ 7.9 KB | same |
| S4 seven-epoch fixture totals, a balance or an absence: a checkpoint 7 epochs (7 days at 4 blocks/s) before the latest header, with its header and committee; 7 catch-up bundles; and the proof reply, which carries the latest header and finalization. That is one epoch more than T1's 6-day-old checkpoint, for margin, and beyond C3's 153-hour window, so not a chain the wallet would adopt. Quorums are equal-weight minimum quorums, headers fixed-width, proofs the largest of 100 sampled; live T1 is M3's. Summed in-process from signed fixtures: the finalizations pass the wallet's weighted verifier, the checkpoint's signature verifies, and the wallet verifies the reply's proof against the header it carries | balance 187,439 B, absence 188,846 B (19 members: 476,415 B, 477,822 B) | balance 507,119 B and absence 508,526 B, each under 1 MB |

## Test plan (spike S4)

S4 builds the formats on Commonware's deterministic runtime in `sim/`, with live consensus at 7 and 19 validators (consensus spec W1 admits only n = 3f + 1), epochs compressed in time, and a public node. In S4, T1's bytes at 7, 19 and 20 members are summed in-process from signed fixtures, with no live consensus and no socket (decision 0030). The quorum finalizations pass the wallet's weighted verifier, the checkpoint's signature verifies, and the wallet verifies each reply's proof against the header the reply carries. The wallet's handoff checks, byte counts at the wallet's socket, and live T1 at 7 and 19 are M3's. C0 is assumed in T1 and T4, since its proof belongs to the staking spec.

| Test | What it does | Pass bar | Rules |
| --- | --- | --- | --- |
| T1 Balance from an old checkpoint | Checkpoint 6 days old; 6 epoch changes since then, each changing weights and one key; prove an existing balance and an absent account | Both verify; total bytes received < 1 MB at 20 validators for the balance and for the absence, each; also reported at 7 and 19, from signed fixtures in S4 and live in M3 (decision 0030) | C2–C4, E1–E5, S1, S2 |
| T2 Old receipt after pruning | Payment at day 0; certificates pruned after 1 hour; at day 6, a phrase-only restore fetches the receipt | Kind-1 proof verifies against the newest header; after one hour no node still holds the old block's original signatures or its non-terminal finalization (both asserted) | H1, RT1–RT6 |
| T3 Forged handoff | Terminal bundles with: wrong committee digest; weight Q − 1; a duplicate signer; a signer outside the committee; another chain's ID; another epoch in the round; another header's digest in the payload; an unsorted, duplicate-key or zero-weight committee; a wrong activation height; a non-terminal header carrying `next_committee`; a header whose epoch is not ⌊height / L⌋; a terminal header without `next_committee`; a committee carried at a height other than last(e); then non-monotonic anchors: a lower height, the same height with another digest, and a higher height with a timestamp not above the anchor's | Every case rejected (the same-height case raises the alarm); committed state unchanged | E1–E4, C5, B1 |
| T4 Stale and conflicting checkpoints | (a) older than the window; (b) below the stored checkpoint; (c) two for one epoch with different digests; (d) one conflicting with a held terminal anchor; (e) signed by a revoked key; (f) case c where the conflicting one is lower than the stored checkpoint; (g) a newer checkpoint while the anchor is usable; (h) the anchor is usable, every node withholds the next handoff bundle, and a valid newer checkpoint is served | a, b, e refused; c, d, f alarm; g stored, not adopted; h anchor kept, C4's message, nothing shown verified | C2–C5, A3, A4 |
| T5 Trust updates | Every A3 condition; R's revocation then a B update; suspension of an R-rooted anchor on a forged chain higher than the real one, then recovery through a B-installed checkpoint; a binary-rooted anchor kept; a newer generation; a binary pinning a revoked key; a revocation that persists across a wallet restart, a replacement by an older-generation binary, and a chain reset | As A3–A6, X1; the revocation is never undone | A3–A6, X1, W3 |
| T6 Freshness and clock | Headers 59 s and 61 s old; a clock 3 min behind | P2 screens | P2 |
| T7 Crash and corruption | Crash before, during and after each step of W2, during catch-up and a proof save; flip one byte of each Metadata copy, then both; delete or alter an indexed object; leave an unindexed object | Resumes at the last commit; nothing shown verified before it; corruption stops with the file named; unindexed object deleted | E5, H2, W2, W3 |
| T8 Recent payment in M2 | Send and receive under a fixed committee; a node that withholds the receipt; one that serves a receipt for another `tx_id`; the sender's nonce advanced by a different transaction with the same nonce, sent from another device | ✓ only with a valid kind-0 proof for the requested `tx_id`; withholding or another transaction gives H3's line, never ✓; a wrong receipt is rejected | H1–H3, P3, RT0 |
| T9 Root equivalence | The same blocks executed (a) with permuted staging order, (b) with a restart mid-chain, (c) by a node synced from a snapshot, (d) with and without pruning, (e) replayed in full from genesis | Identical `state_root` at every height | S3 |
| T10 Budgets and sum check | A node streaming endless bundles; oversized proofs; a node that stalls one request past 10 s; nodes whose responses together exceed 60 s, 4 MiB or the verification count; a node omitting one receipt | The stalled request is abandoned and the next node tried; each cumulative limit stops the command with B2's message; H5 warning | B1, B2, H5 |
| T12 Round-2 regressions | (a) The anchor has expired and the only checkpoint served is itself outside the window. (b) The anchor expires mid-command, between catch-up bundles and between proof verification and output. (c) A receipt naming the account as recipient with `status ≠ 0`, and one with a non-transfer `tx_type`. (d) A revocation commit, then the newer Metadata copy is corrupted; then both copies | (a) recorded at most, not adopted, C6; (b) no verified output after expiry, C6; (c) no Received ✓; (d) the revocation survives; with both copies corrupt, the wallet stops | C2–C4, E4, E6, H2, W2, W3 |
| T11 Window boundary | Anchors at T + 153 h − 1 s and T + 153 h, with certified time skewed by ±J and the wallet clock by ±K; the staking model cases named in C0 supply the liability side | Usable just inside the window and refused at it, with every skew; the margins cover the skews | C0, C3 |

Fuzzing covers every decoder in B1. Vectors are published under `crates/wallet/vectors/`.

## Notes for other specs

- **Protocol:** the HeaderV1 prefix and the block digest; the committee record; genesis commits epoch 0's committee in `next_committee`; genesis fixes L.
- **Consensus:** the finalize payload is the 100-byte coding commitment (signer spec corrected). The wallet uses Patch 2's verifier unchanged.
- **Execution:**
  - state scheme 1 and its canonical order (S3);
  - the provisional receipt;
  - `receipts_root` and `history_root` from M2;
  - store account keys apart from the balance leaf, so balance proofs stay small;
  - every change to an account's balance, including fees, creation fees, rewards and slashing, appears in a receipt naming the account (H5). If that would require receipts for every reward or fee change, the execution spec may drop H5 instead.
- **Staking (M3):** the accountability invariant (C0) and F2; the committee order and canonical checks (E3); L ≈ 1 day of blocks.
- **Crypto:** the roles `checkpoint`, `trust-update`, `release-genesis` and `release-binary`.

## Open questions

None open. Resolved by the owner on 2026-12-08 (Codex round 1):
1. Fork evidence across views is deferred to the M3 staking spec as open finding F2, closed before M5; checkpoints are gated on it (C0).
2. The Windows wallet runs under WSL2 for now (decision 0019); upstream issue draft 4 asks to split QMDB proof verification from the runtime.
3. E, K, J, F, the checkpoint cadence and the budgets are testnet defaults that S4 tunes.
4. Epochs are a fixed block count of about one day; the exact number is set in M3.
5. History completeness is accepted as unproven; the wallet warns when receipts don't add up (H5).
6. Account keys are stored apart from the balance leaf (note to the execution spec).

## Changelog

- 2026-12-08: first draft. Owner decisions: `history_root` (0011), trust updates with a pre-signed revocation (0012), staged build (0015). Also the trust window (0013) and state scheme 1 (0014).
- 2026-12-08: revised after Codex round 2. A checkpoint must itself be within the window before adoption (C2, C4). Usability is rechecked before every transition and every verified output (E6). Received ✓ needs `status = 0` and a transfer (H2). Revocation commits sync the Metadata twice (W2). Replacing C suspends trust through the old C (A4). Recorded checkpoints are separate from adopted ones (C2). The H3 label is "Nonce advanced; payment unconfirmed". Origin is now a checkpoint-key fingerprint (decision 0020, which supersedes 0017). Test T12.
- 2026-12-08: revised after Codex round 1 (`prompts/reviews/wallet-trust-spec-codex-findings.md`):
  - recent receipt proofs moved to M2, and nonce-only is "included, unconfirmed" (0018 supersedes 0015);
  - the window is conditional on the staking accountability invariant and the timestamp error J, so 153 h; checkpoints are gated on it; F2 added (0016 supersedes 0013);
  - a usable anchor is never overridden;
  - one acceptance predicate (E4) with the canonical epoch mapping, boundary checks and monotonic anchors;
  - the release-key compromise model is corrected and revocation suspends R-rooted anchors (0017 supersedes 0012);
  - conflict checks run before monotonic filtering;
  - network state survives chain resets, and binary precedence is by generation;
  - one commit point (W1–W3);
  - budgets (B2), and finalization fuzzing;
  - the canonical QMDB order and root-equivalence tests;
  - the H5 sum check;
  - bounds taken from Commonware's `max_encode_size`;
  - the Windows wallet under WSL2 (0019);
  - tests T8–T11, from Codex's missing-tests list (verbatim review saved in round 1).
- 2026-12-09: the state proof's `account` and the QMDB key grow to 32 bytes (owner's address decision, crypto spec and decision 0021); later offsets shift by 8. The checkpoint-key fingerprint is the crypto spec's key fingerprint.
- 2026-12-10: S4 corrections (storage spec): scheme 1 uses QMDB's own root bagging, `BackwardFold`, not `ForwardFold` (QMDB does not let it be set); the provisional receipt's `sender` and `recipient` grow to 32 bytes (decision 0021), so a receipt is 132 bytes. The QMDB instance, history MMR, receipt BMT, proof serving and sync are fixed in `docs/spec/storage.md`.
- 2026-12-10: Codex round 1 on the storage spec: S4 runs live consensus at 7 and 19 validators, keeping the 20-validator byte targets with signed wallet fixtures; T2 asserts that the original signatures and the old non-terminal finalization are gone after one hour.
- 2026-12-10: B1 gains the proof request frame bound, at most 128 bytes (storage spec P2, Codex round 2).
- 2026-12-11: build order (decision 0025, owner): checkpoint adoption and trust updates with revocation (A3–A6) ship together in M3, both gated on C0 and F2; the release-key tooling for trust updates moves to M3; M4 keeps signed releases and coordinated restart.
- 2026-12-11: proof request and reply frames (draft, decision 0026): one request per frame with a wallet-chosen `id` and the digest of the anchor the wallet holds; a reply carrying `ok`, `invalid`, `expired` or `busy`, and for `ok` the proof and the anchor bundle unless the wallet holds that anchor. B1 gains the reply bound.
- 2026-12-12 (owner, Codex round 1 on the frames):
  - the wallet matches each reply to its request exactly: account, or height and receipt index, with the index check in `ReceiptProof::verify`;
  - one fixed reply cap, `REPLY_MAX` = 512 KiB, for 127 members and the largest proof, checked before decoding;
  - CW's network message limit is at least the largest message of any kind;
  - the bundle is omitted only for the anchor the request named; otherwise the wallet rejects the reply;
  - replies are matched by peer and `id`, and duplicates and late replies are dropped;
  - P2's drops and `invalid` answers are stated exactly;
  - a terminal anchor's bundle carries its committee record.
- 2026-12-12: scheme 1's key is the account's tagged balance-leaf key, not the account hash (execution spec A2, decision 0035). The state-proof vectors are regenerated.
- 2026-12-14 (execution BV2, decision 0050): J bounds how far a certified time can run ahead of true time; a lag only shortens C3's window.
- 2026-12-15 (M1 PR 9c-1; decision 0054 D-4 and the owner's rulings): X1a–X1e, the local devnet's chain: only the genesis file is trusted, once per command; no network state; a re-init keeps nothing of the old chain; every output is labelled `DEVNET`; one wallet command at a time per devnet.
- 2026-12-15 (9c-1 Codex code round 2, process rule 3; owner): W1–W3 keep objects in a Commonware journal, not files; W3 accepts only keys 2 and 3, re-checks the stored anchor through E4, and drops a store whose commit failed.
- 2026-12-15 (M1 PR 9c-2; decision 0054 D-5): W4, the wallet's keys at rest.
- 2026-12-16 (M1 PR 9c-3; decision 0054, owner): W4 keeps the address in clear (key 2); P3's M1 line.
- 2026-12-16 (M1 PR 9c-4; decision 0054, owner): W4's version 0x02 for a wallet with no passphrase; X1e's header line.
- 2026-12-16 (owner, decision 0054; network D6): the selector may name the wallet's client key; `import-unfinished` refused.
