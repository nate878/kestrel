# Spec: state and history storage

Status: draft (spike S4)
Owner approval: decisions O-S1 to O-S3 taken on 2026-12-10 (decision 0024); spec review pending

## Purpose

The wallet proves balances, absences and payments against three roots in every header: `state_root`, `history_root` and `receipts_root` (wallet-trust spec). This spec fixes how validators and public nodes build those roots with Commonware's QMDB, MMR and BMT, so every node computes identical roots, and how a node serves the proofs. It also records what spike S4 confirmed in the pinned Commonware, and the two places where the wallet-trust spec was wrong about it.

## Scope

**Covers:**
- the QMDB instance behind state scheme 1, and how a block's changes become a root (Q1–Q6);
- the history MMR behind `history_root` (M1–M4);
- the receipt BMT behind `receipts_root` (R1–R2);
- building and serving proofs (P1–P4);
- state and history sync for a new or wiped node (Y1–Y2);
- the Commonware pin, and what moves with it (V1–V2);
- the S4 tests that are not already in the wallet-trust spec, and the measurements S4 must report.

**Does not cover (owned elsewhere):**
- the wallet's verification rules, formats, retention windows and the S4 tests T1–T12 (wallet-trust spec). This spec adds to them and changes only the two items under Corrections;
- the account value encoding, fees and which records exist (execution spec);
- atomic commit of a block with its state and receipts, the write-ahead log and crash recovery (execution spec; S5);
- how blocks reach a node (consensus spec, node spec).

## Definitions

- **CW**: Commonware at `2a4fd93` (v2026.11.0). `CW path:line` cites that tree.
- **QMDB**: CW's `storage::qmdb`. **Current**: its variant that proves a key's present value and absence (CW `storage/src/qmdb/current/mod.rs:1-30`).
- **Applied state**: the QMDB state a node has applied and synced. **Merkleized batch**: a batch whose root is computed but not applied (CW `storage/src/qmdb/mod.rs:15-24`).
- **scheme1(r)**: `H("KESTREL-STATE", 0x0001 ‖ r)` (wallet-trust, State proof).
- **Finalized tip**: the highest finalized block a node has stored.

## State and formats

### QMDB instance (scheme 1)

| Parameter | Value | Root-relevant |
| --- | --- | --- |
| Variant | `qmdb::current::ordered::variable::Db` | yes |
| Merkle family | `merkle::mmr` | yes |
| Hasher | `Sha256`, with QMDB's own root bagging, `Bagging::BackwardFold`, fixed by CW and not configurable (CW `storage/src/qmdb/mod.rs:252-258`) | yes |
| Bitmap chunk N | 32 bytes | yes |
| Key | 32 bytes | yes |
| Value | variable encoding, 1 to 4,096 bytes (wallet-trust B1) | yes |
| Floor policy | `floor::Proportional`, through the default `merkleize` | yes |
| Commit metadata | none | yes |
| Translator, caches, buffers, parallel strategy | node-local | no (T9 (f), Q2) |

**Why `variable`:** the execution spec stores an account's keys apart from its balance leaf (wallet-trust, Notes for other specs). That needs two value sizes under one root. With `fixed`, the balance leaf would be padded to the key record's size, so the proofs would no longer be small. A second database would mean a second root, which changes scheme 1.

**Provisional records for S4:** S4 uses a 32-byte balance leaf under the account hash, and a 1,408-byte key record under a second 32-byte key. The execution spec fixes both and may change them. S4 reports proof sizes for both shapes.

### History MMR

A persisted `merkle::full` MMR (CW `storage/src/merkle/persisted/full.rs`), family `merkle::mmr`, hasher `merkle::hasher::Standard<Sha256>` with `Bagging::ForwardFold` (wallet-trust H1). Leaf i is the block digest of height i, added with the hasher's leaf hashing (CW `merkle/hasher.rs:44-47`). `history_root` of the header at height h is its root over leaves 0 … h − 1; for genesis, over no leaves.

### Receipt BMT

CW `bmt::Builder<Sha256>` over the receipt leaf digests in transaction order, built into a `Tree` (CW `storage/src/bmt/mod.rs:85-126`). Receipt proofs come from `Tree::proof(index)` (CW `bmt/mod.rs:223`).

## Rules

### State (Q)

Q1. **One instance.** Every validator and public node holds state in exactly the instance above. A node that opens a database with any root-relevant parameter different refuses to start.
- Proved by: unit test `qmdb_config_pinned` (the configuration is a constant; changing any root-relevant field changes the genesis root vector); vector `vectors/state-genesis-root.json`.

Q2. **One batch per block.** A block's state changes are one batch (wallet-trust S3): each touched key is staged once with its final value or a delete, then the batch is merkleized with the default `merkleize`. The header's `state_root` is scheme1 of that batch's root.
- Proved by: wallet-trust T9 (a)–(e); T9 (f): two translators and both the sequential and the parallel strategy give the same roots.

Q3. **Unfinalized blocks are merkleized, never applied.** A proposer or verifier computes `state_root` for a block that is not yet finalized from a merkleized batch chained on its parent's batch. A batch is applied only when its block is finalized and stored. When a sibling is finalized instead, its batches become stale and are dropped (CW `qmdb/current/mod.rs:9-23`).
- Proved by: unit tests `speculative_root_equals_applied_root` and `stale_sibling_batch_dropped`.

Q4. **Applied state is the finalized tip.** After a block is applied and synced, the applied state's root r satisfies scheme1(r) = the finalized tip's `state_root`, and the history MMR's root equals the `history_root` of the header after the tip. A mismatch is corruption: the node stops.
- Proved by: unit test `applied_root_matches_finalized_tip`; fault-injection test `root_mismatch_stops_node`.

Q5. **Absence.** An absent account is proved by CW's `ExclusionProof`, in both forms: between two neighbours, and the `Commit` form for an empty database (CW `qmdb/current/ordered/db.rs:134-165`).
- Proved by: wallet-trust vectors `state-proof-*` (absent between neighbours, absent in an empty database), generated by S4 from this instance.

Q6. **No proofs against older roots.** CW's Current proofs authenticate against the present root only (CW `qmdb/current/ordered/db.rs:104-110`). `any::historical_proof` (CW `storage/src/qmdb/any/db.rs:535`) proves an operation at an older log size, but not that the value is still current, so it cannot prove a balance. Kestrel uses neither: state proofs are served against the finalized tip only (wallet-trust S2, P1 below). This answers the design's question for S4: proofs against older state roots are not supported, and the wallet does not need them.

### History (M)

M1. **Root.** `history_root` is computed as in State and formats. The digest of height i is appended once, as leaf i.
- Proved by: vector `vectors/history-root.json` (roots for 0, 1, 2, 3, 7 and 64 leaves); unit test `history_root_matches_header`.

M2. **Same lifecycle as state.** The proposer of height h + 1 needs digests up to h, whose block may not be finalized yet. Unfinalized leaves live in a merkleized batch chained on the persisted MMR, and are applied when their block is finalized (CW `merkle/persisted/full.rs:83`, `909-923`). Q3 and Q4 apply to the MMR as they do to state.
- Proved by: unit test `history_speculative_equals_applied`.

M3. **Pruning keeps the root.** A node prunes leaves below the retention window (wallet-trust RT1, RT2) with `prune`, which keeps the pinned nodes the root and proofs need (CW `full.rs:789`, `882`). The root is unchanged, and every retained leaf still has a proof.
- Proved by: unit test `history_prune_keeps_root_and_proofs`; wallet-trust T9 (d).

M4. **Proofs at the anchor's size.** A kind-1 receipt proof is generated with `historical_proof(leaves = A.height, loc = header.height)` (CW `full.rs:946`), so it verifies against `A.history_root` even if the node's MMR has grown since.
- Proved by: unit test `history_proof_at_anchor_size`; wallet-trust T2.

### Receipts (R)

R1. **Root.** `receipts_root` is the BMT root over the block's receipt leaf digests in transaction order. An empty block has the BMT root of zero leaves (wallet-trust, Receipt).
- Proved by: vector `vectors/receipts-root.json` (0, 1, 2, 3 and 1,000 leaves).

R2. **Proofs.** A receipt proof's branch is `Tree::proof(index)`. It is rebuilt from the stored receipts when served; the tree is not stored.
- Proved by: wallet-trust vectors `receipt-proof-*`; T8.

### Serving proofs (P)

P1. **One state, one header.** A node builds a state proof and chooses the header it sends in one step that no block application can interleave with. The header is the finalized tip, and its `state_root` is scheme1 of the root the proof was built against.
- Proved by: `kestrel-node` test `state_proof_matches_served_header` (wallet-trust S2), run while blocks are applied concurrently.

P2. **Self-check before sending.** The node verifies each state and receipt proof it builds, exactly as the wallet would, before sending it. A proof that fails its own check means the stored state is corrupt, and the node stops.
- Proved by: fault-injection test `self_check_failure_stops_node`.

P3. **Bounded work per request.** Each request builds at most one state proof or one receipt proof. Requests are rate-limited on the public-node ingress channel (design, Networking).
- Proved by: node spec (M2).

P4. **Upstream panic on an inconsistent log.** CW's `exclusion_proof` panics, through `unreachable!` and `assert_eq!`, if the last log operation is not a `Commit` with its own floor (CW `qmdb/current/ordered/db.rs:150-160`; unchanged on CW `main`). That only happens when stored state is already inconsistent, and stopping is then the required result. Accepted by the owner (decision 0024): it is reached only on already-corrupt state, so the process stops, as "corruption stops the node" requires, though through a panic rather than an orderly stop. Kestrel adds no local patch. An upstream issue asks for an error in its place (Upstream issue draft).

### Sync (Y)

Y1. **State sync to a finalized header.** A new or wiped node chooses a finalized header X verified through its certificate (node spec). It obtains the QMDB root r from a peer and checks scheme1(r) = X.`state_root`. Only then does it run CW's Current sync to target r (CW `storage/src/qmdb/current/sync`). The synced database's root must equal r, otherwise the sync is discarded and retried from another peer.
- Proved by: wallet-trust T9 (c); unit test `sync_rejects_root_not_in_header`.

Y2. **History sync.** The node initializes the history MMR with `init_sync` at X.height leaves, with pinned nodes from a peer (CW `full.rs:480`), and checks its root against X.`history_root` before use.
- Proved by: unit test `history_sync_checks_root`.

### Commonware version (V)

V1. **S4 runs at the current pin.** Every vector and size in this spec is produced at `2a4fd93`.

V2. **Re-run at the pin bump.** The handshake spec's P1 moves the pin. QMDB, the MMR and the BMT have changed upstream since `2a4fd93` (71 files under `storage/src/qmdb` alone at CW `main` `e8bfa4c`). When the pin moves, every S4 vector and T9 are re-run. No chain exists yet, so a changed root only regenerates the vectors, with owner approval. Decision 0014's scheme 2 applies only once a chain is running.
- Proved by: the pin-bump pull request reruns `kestrel-execution`, `kestrel-wallet` and the S4 simulations.

## Corrections to the wallet-trust spec (in this pull request; approved, decision 0024)

- **QMDB bagging:** wallet-trust's scheme 1 listed `Bagging::ForwardFold` for QMDB. QMDB fixes its own root bagging to `BackwardFold` (CW `qmdb/mod.rs:252-258`), and the parameter is not configurable. Scheme 1 now says "QMDB's own root bagging". The history MMR keeps `ForwardFold`, which is Kestrel's choice there (H1).
- **Receipt account fields:** decision 0021 grew account hashes from 24 to 32 bytes in every layout that carries one. The provisional receipt still had 24-byte `sender` and `recipient`. They are now 32 bytes each, so the receipt is 132 bytes and later offsets shift.

## Failure handling

| Event | Result |
| --- | --- |
| Applied root differs from the finalized tip's `state_root` or `history_root` | Corruption: the node stops (Q4) |
| A built proof fails its own check | Corruption: the node stops (P2) |
| A synced root differs from the header's | Sync discarded, another peer tried (Y1, Y2) |
| A stale batch after a sibling is finalized | Dropped (Q3) |
| QMDB or journal checksum failure | CW reports corruption; the node stops |
| CW `exclusion_proof` on an inconsistent log | The process panics: the node stops (P4, decision 0024) |

## Security argument

Assumptions: SHA-256 is collision resistant; CW's QMDB, MMR and BMT verifiers are sound as pinned; finalized blocks are agreed (consensus spec).

- **One root per state.** Every root-relevant parameter is fixed (Q1), each block is one batch (Q2), and QMDB stages by key order, so staging order cannot change the root (wallet-trust S3). Honest nodes therefore compute identical roots, and a header's roots are the ones its committee signed.
- **Proofs only from finalized state.** Applied state is always the finalized tip (Q3, Q4), and each proof is checked against that tip's header before it is sent (P1, P2). A node never serves a proof against a block that may still be replaced.
- **History survives pruning.** Pinned nodes keep the root and the retained proofs (M3), and kind-1 proofs are built at the anchor's size (M4).
- **Sync trusts only headers.** A synced database or MMR is used only if its root matches a certified header (Y1, Y2).

## Test plan

S4 runs wallet-trust T1–T12 and adds the tests below, in `crates/execution` (state and history), `crates/wallet` (verifiers and vectors) and `sim/` (scenarios). The node's serving paths are built in `sim/` against CW's deterministic runtime, until `kestrel-node` exists.

| Rules | Tests |
| --- | --- |
| Q1 | `qmdb_config_pinned`, `vectors/state-genesis-root.json` |
| Q2 | wallet-trust T9 (a)–(e), T9 (f) (two translators, sequential and parallel) |
| Q3–Q4 | `speculative_root_equals_applied_root`, `stale_sibling_batch_dropped`, `applied_root_matches_finalized_tip`, `root_mismatch_stops_node` |
| Q5 | wallet-trust `state-proof-*` vectors |
| M1–M4 | `vectors/history-root.json`, `history_root_matches_header`, `history_speculative_equals_applied`, `history_prune_keeps_root_and_proofs`, `history_proof_at_anchor_size` |
| R1–R2 | `vectors/receipts-root.json`, wallet-trust `receipt-proof-*` |
| P1–P2 | `state_proof_matches_served_header` (with concurrent application), `self_check_failure_stops_node` |
| Y1–Y2 | `sync_rejects_root_not_in_header`, `history_sync_checks_root`, wallet-trust T9 (c) |

**Measurements S4 reports.** These replace wallet-trust's estimates in its Sizes table:
- state proof size, present and absent, at 10⁴, 10⁶ and 10⁷ accounts, with keys stored apart and with keys in the leaf;
- T1's total bytes at 7 and 20 validators;
- the kind-1 receipt proof at 7 days of blocks;
- proof build time and QMDB disk use at 10⁶ accounts, on the benchmark drive (rested, as the drive note requires).

## Upstream issue draft (owner files it)

> **[storage/qmdb] `current::ordered::Db::exclusion_proof` panics on an inconsistent log; return an error instead**
>
> `exclusion_proof` on an empty database reads the last log operation and, at v2026.11.0 (`storage/src/qmdb/current/ordered/db.rs:150-160`, unchanged on `main`), calls `unreachable!` if it is not a `Commit` and `assert_eq!` if the commit's floor is not its own location. Both conditions mean the persisted state is inconsistent.
>
> A server that builds exclusion proofs for remote clients reaches this from a network request. Stopping is the right outcome on corrupt state, but a panic gives the application no orderly shutdown and no error to report.
>
> **Ask:** return a corruption error from `exclusion_proof` (for example a new `Error::Corrupt` variant, or the existing one used for inconsistent persisted state) in both places. Callers can then stop cleanly. Test: a database whose last operation is replaced with a non-`Commit`, and one with a mismatched floor, each return the error rather than panicking.

## Open questions

None open. Resolved by the owner on 2026-12-10 (decision 0024):
- **O-S1:** accept the absence-proof panic on already-corrupt state (P4); the upstream issue above is filed by the owner.
- **O-S2:** variable-size QMDB for two record shapes under one root (State and formats).
- **O-S3:** both wallet-trust corrections approved.

## Changelog

- 2026-12-10: first draft (S4). Pinned-CW findings: QMDB root bagging is `BackwardFold` and fixed; Current proves only against the present root (Q6); `exclusion_proof` panics on an inconsistent log (P4). Wallet-trust corrected for bagging and the receipt's account width.
- 2026-12-10: owner decisions O-S1 to O-S3 (decision 0024): the panic accepted with an upstream issue draft, variable-size QMDB, both wallet-trust corrections approved.
