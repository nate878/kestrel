# Spec: state and history storage

Status: draft (spike S4), revised after Codex round 1
Owner approval: decisions O-S1 to O-S3 taken on 2026-12-10 (decision 0024); spec review pending

## Purpose

The wallet proves balances, absences and payments against three roots in every header: `state_root`, `history_root` and `receipts_root` (wallet-trust spec). This spec fixes:
- how validators and public nodes build those roots with Commonware's QMDB, MMR and BMT, so every node computes identical roots;
- when a block's state becomes durable and visible;
- how a node serves proofs within fixed limits;
- how a new or wiped node syncs.

It also records what spike S4 confirmed in the pinned Commonware, and two places where the wallet-trust spec was wrong about it.

## Scope

**Covers:**
- the QMDB instance behind state scheme 1, and how a block's changes become a root (Q1–Q7);
- the certification gate, finalized application and tip publication (G1–G4);
- the history MMR behind `history_root` (M1–M4);
- the receipt BMT behind `receipts_root` (R1–R2);
- building and serving proofs (P1–P6);
- state, history, header and receipt sync for a new or wiped node (Y1–Y4);
- the Commonware pin (V1–V2);
- the S4 tests that are not already in the wallet-trust spec, and the measurements S4 must report.

**Does not cover (owned elsewhere):**
- the wallet's verification rules, formats, retention windows and the S4 tests T1–T12 (wallet-trust spec). This spec adds to them and changes only the items under Corrections;
- the account value encoding, fees and which records exist (execution spec);
- the write-ahead log's byte format (execution spec). This spec fixes only its place in the commit order (G1–G3);
- how blocks reach a node, and how a syncing node finds a certified header (consensus spec, node spec).

## Definitions

- **CW**: Commonware at `2a4fd93` (v2026.11.0). `CW path:line` cites that tree.
- **QMDB**: CW's `storage::qmdb`. **Current**: its variant that proves a key's present value and absence (CW `storage/src/qmdb/current/mod.rs:1-30`).
- **Canonical root**: a Current database's root, which combines its ops root, its grafted root and any pending or partial chunk digests. **Ops root**: the root of its operation log alone (CW `qmdb/current/sync/mod.rs:7-24`).
- **Merkleized batch**: a batch whose root is computed but not applied. **Applied state**: what a node has applied and synced (CW `storage/src/qmdb/mod.rs:15-24`).
- **scheme1(r)**: `H("KESTREL-STATE", 0x0001 ‖ r)`, for a canonical root r (wallet-trust, State proof).
- **WAL**: the node's write-ahead log of certified blocks (execution spec).
- **Applied height a**: the height of the last block whose state, history leaf and receipts are durably committed. **Published tip**: the block that proof serving and every reader treat as current.
- **Retention boundary b**: the lowest height whose header and receipts a node keeps (wallet-trust RT0, RT1). It is 0 while the chain is younger than the window.

## State and formats

### QMDB instance (scheme 1)

| Parameter | Value | Root-relevant |
| --- | --- | --- |
| Type | `qmdb::current::ordered::variable::Db<mmr::Family, E, K, V, Sha256, T, 32, S>` (CW `qmdb/current/ordered/variable.rs:18-28`) | yes |
| Merkle family | `merkle::mmr` | yes |
| Hasher | `Sha256`, with QMDB's own root bagging, `Bagging::BackwardFold`, fixed by CW and not configurable (CW `storage/src/qmdb/mod.rs:252-258`) | yes |
| Bitmap chunk N | 32 bytes | yes |
| Key K | `commonware_utils::sequence::FixedBytes<32>` | yes |
| Value V | `Vec<u8>` through `VariableEncoding<Vec<u8>>`, codec config `RangeCfg(1..=4,096)` (wallet-trust B1) | yes |
| Floor policy | `floor::Proportional`, through the default `merkleize` | yes |
| Commit metadata | none | yes |
| Genesis | the genesis key-value set (execution spec), staged as one batch onto an empty database and merkleized like any block (Q2) | yes |
| Translator T, caches, buffers, strategy S | node-local | no (T9 (f), Q2) |

**Why `variable`** (decision 0024): the execution spec stores an account's keys apart from its balance leaf (wallet-trust, Notes for other specs). That needs two value sizes under one root.

**Provisional records for S4:** a 32-byte balance leaf under the account hash, and a 1,408-byte key record under a second 32-byte key. The execution spec fixes both. S4 reports proof sizes for both shapes.

**Storage configuration ID:** `H("KESTREL-STORAGE-CONFIG", encoding)`, where the encoding is every root-relevant row above, the history MMR's parameters and the CW version string, in a fixed order, length-prefixed. It is written into the node's data directory when the databases are created.

### History MMR

A persisted `merkle::full` MMR (CW `storage/src/merkle/persisted/full.rs`), family `merkle::mmr`, hasher `merkle::hasher::Standard<Sha256>` with `Bagging::ForwardFold` (wallet-trust H1). Leaf i is the block digest of height i, added with the hasher's leaf hashing (CW `merkle/hasher.rs:44-47`). `history_root` of the header at height h is its root over leaves 0 … h − 1 with `inactive_peaks = 0`; for genesis, over no leaves. Every root and proof in this spec uses `inactive_peaks = 0`.

### Receipt BMT

CW `bmt::Builder<Sha256>` over the receipt leaf digests in transaction order, built into a `Tree` (CW `storage/src/bmt/mod.rs:85-126`). Receipt proofs come from `Tree::proof(index)` (CW `bmt/mod.rs:223`).

### Limits

Testnet constants in the node crate, not configuration options; S4 tunes them and reports the values.

| Limit | Value |
| --- | --- |
| Proof jobs queued | 64; a request beyond it is answered `busy` |
| Proof jobs running at once | 2 |
| Deadline per proof job, from admission | 2 s; it is then dropped and answered `busy` |
| Receipts per block (bounds one BMT rebuild) | the block byte limit ÷ the smallest transaction (protocol spec) |
| Sync: outstanding requests (CW `max_outstanding_requests`) | 4 |
| Sync: operations per fetch (CW `fetch_batch_size`) | 1,024 |
| Sync: bytes per response | 1,024 × the largest encoded operation, plus its range proof (B1's bounds) |
| Sync: per-request timeout | 10 s |
| Sync: retries | 3 per peer, at most 8 peers per sync attempt; then the sync fails and is reported |
| Headers or receipts per backfill response | 256 blocks |

## Rules

### State (Q)

Q1. **One instance, checked at open.** Every validator and public node holds state in exactly the instance above. At open the node compares the stored storage configuration ID with its own and refuses to start on a mismatch or a missing ID, before CW opens any database. Every value is checked against `1..=4,096` bytes before it is staged, and CW's codec configuration rejects any other length on read.
- Proved by: unit tests `qmdb_config_pinned` (the ID changes when any root-relevant parameter changes, including the value bound, which leaves the genesis root unchanged), `config_id_mismatch_refuses_open`, `value_bound_on_write` and `value_bound_on_read`; vector `vectors/state-genesis-root.json` (a fixed genesis set → root).

Q2. **One batch per block.** A block's state changes are one batch (wallet-trust S3): each touched key is staged once with its final value or a delete, then the batch is merkleized with the default `merkleize`. The header's `state_root` is scheme1 of that batch's canonical root.
- Proved by: wallet-trust T9 (a)–(e); T9 (f): two translators and both the sequential and the parallel strategy give the same roots.

Q3. **Unfinalized blocks are merkleized, never applied.** A proposer or verifier computes the roots of a block that is not yet finalized from a merkleized batch chained on its parent's batch. When a sibling is finalized instead, its batches become stale and are dropped (CW `qmdb/current/mod.rs:9-23`).
- Proved by: unit tests `speculative_root_equals_applied_root` and `stale_sibling_batch_dropped`.

Q4. **Applied state matches its header.** After a block at height a is committed (G2), the applied state's canonical root r satisfies scheme1(r) = header(a).`state_root`. A mismatch is corruption: the node halts.
- Proved by: unit test `applied_root_matches_header`; fault-injection test `root_mismatch_halts`.

Q5. **Absence.** An absent account is proved by CW's `ExclusionProof`, in both forms: the cyclic span between neighbours (one key alone is its own neighbour), and the `Commit` form for an empty database (CW `qmdb/current/ordered/db.rs:134-165`).
- Proved by: wallet-trust vectors `state-proof-*` (absent between neighbours, absent with one key in the database, absent in an empty database), generated by S4 from this instance.

Q6. **Tip state proofs only.** CW's Current proofs authenticate against the present canonical root only (CW `qmdb/current/ordered/db.rs:104-110`). `any::historical_proof` (CW `qmdb/any/db.rs:535`) proves an operation at an older log size, not that a value is current, so it cannot prove a balance. State proofs are served against the published tip only (wallet-trust S2, P1). Payments are proved historically through receipt proofs (wallet-trust H1), never through historical state proofs.

Q7. **The two panics in `exclusion_proof` are invariant checks** (decision 0024). CW's `exclusion_proof` panics, through `unreachable!` and `assert_eq!`, if an empty database's last operation is not a `Commit` with its own floor (CW `qmdb/current/ordered/db.rs:150-160`; unchanged on CW `main`). Neither state can come from disk corruption or network input:
- init rewinds the log to its last `Commit`;
- merkleizing a batch that empties the database sets the commit's floor to its own location (CW `qmdb/any/batch.rs:1447-1481`).

Only a CW writer bug, or tampering that passes the checksums, reaches them. Kestrel accepts this and adds no patch. A panic in the proof-serving task must still stop the node: the runtime runs with CW's `catch_panics` off, so a task panic ends the process with a non-zero status (P6).
- Proved by: integration test `proof_task_panic_exits_process` (a test-only hook panics inside a proof job; the node process exits non-zero, and no later request is answered).

### Certification, commit and publication (G)

G1. **Certification gate.** A node answers a block's certification with success only after:
1. it has executed the whole block;
2. it has validated every header root against its own merkleized state batch, staged history leaf and receipt tree;
3. it has written the block, with its receipts, to the WAL and synced it.

Any failure answers certification with failure. This is the Finalizing hard rule; the consensus spec's B3 relies on it.
- Proved by: unit test `certify_waits_for_execution_and_wal_sync` (certification blocks until a fault-injected WAL sync completes, and fails if execution or validation fails); T6's kill-at-release run on real S4 execution.

G2. **Finalized application, in parent order.** When a block at height a + 1 is finalized, and only once a = its parent's height, the node:
1. applies that block's state batch alone, never a descendant's batch. Applying a descendant would apply pending ancestors implicitly;
2. stages the history leaf (M2);
3. commits QMDB and the history MMR durably;
4. records a + 1 as applied.

A block finalized ahead of its parent waits. Its WAL entry already makes it durable (G1).
- Proved by: unit tests `apply_in_parent_order` (finalizations delivered out of order are applied in height order) and `never_apply_descendant_batch`.

G3. **Publication after commit.** The published tip moves to a + 1 only after G2's commit has succeeded. No proof, RPC answer or local reader ever sees state that is not committed, and the tip never moves backward.
- Proved by: unit test `tip_published_after_commit`.

G4. **Restart and committed boundary.** Before a node reopens for service after any stop, it:
1. verifies the committed boundary: QMDB's canonical root and the MMR's root and leaf count match header(a), by Q4 and M1;
2. re-applies, through G2, every finalized block above a that the WAL holds;
3. publishes only then.

If the stored roots match no stored header, the node halts as corrupt.
- Proved by: crash tests `crash_between_wal_qmdb_mmr_publish` (a crash before and after each of G1 step 3 and G2 steps 1–4, and before G3; each restart ends at a consistent published tip with no finalized block lost).

### History (M)

M1. **Root.** `history_root` is computed as in State and formats.
- Proved by: vector `vectors/history-root.json` (roots for 0, 1, 2, 3, 7 and 64 leaves).

M2. **Append with checks before and after.** Before appending block h's digest, the MMR holds exactly h leaves and its root equals header(h).`history_root`. After staging the append, it holds h + 1 leaves, and its staged root equals the root the node computed for h's successor when certifying it, if it has done so. The digest is appended once. Unfinalized leaves live in a merkleized batch chained on the persisted MMR (CW `merkle/persisted/full.rs:83`, `909-923`), and are applied only by G2.
- Proved by: unit tests `history_checked_before_append`, `history_count_and_root_after_append` and `history_speculative_equals_applied`.

M3. **Pruning keeps the root.** A node prunes leaves below b with `prune`, which keeps the pinned nodes the root and proofs need (CW `full.rs:789`, `882`). The root is unchanged, and every retained leaf still has a proof.
- Proved by: unit test `history_prune_keeps_root_and_proofs`; wallet-trust T9 (d).

M4. **Proofs at the anchor's size.** A kind-1 receipt proof is generated with `historical_proof(leaves = A.height, loc = header.height)` (CW `full.rs:946`), so it verifies against `A.history_root` even if the node's MMR has grown since.
- Proved by: unit test `history_proof_at_anchor_size`; wallet-trust T2.

### Receipts (R)

R1. **Root.** `receipts_root` is the BMT root over the block's receipt leaf digests in transaction order. An empty block has the BMT root of zero leaves (wallet-trust, Receipt).
- Proved by: vector `vectors/receipts-root.json` (0, 1, 2, 3 and 1,000 leaves).

R2. **Proofs.** A receipt proof's branch is `Tree::proof(index)`, rebuilt from the block's stored receipts when served; the tree is not stored. The rebuild is bounded by the receipts-per-block limit.
- Proved by: wallet-trust vectors `receipt-proof-*`; T8.

### Serving proofs (P)

P1. **One state, one header.** A state proof is built against the published tip, in one step that G3 cannot interleave with. It is sent with that tip's header, whose `state_root` is scheme1 of the root the proof was built against.
- Proved by: `kestrel-node` test `state_proof_matches_served_header` (wallet-trust S2), run while blocks are applied concurrently.

P2. **Requests checked before any work.** Before a job is queued, the request must decode exactly within wallet-trust B1. A receipt request must also name a height in [b, published tip] and an index below that block's receipt count. Otherwise the request is answered:
- `invalid` for a malformed request;
- `expired` for a height below b or above the tip.

Neither costs a proof build.
- Proved by: unit tests `invalid_request_rejected_before_build` and `expired_request_rejected_before_build`.

P3. **Bounded work.** Proof jobs obey the Limits table: a bounded queue, two builders, a per-job deadline, and at most one proof per request. Each response is checked against wallet-trust B1's size bound before it is sent. Requests are also rate-limited per peer on the public-node ingress channel (design, Networking).
- Proved by: unit tests `proof_queue_full_answers_busy`, `proof_job_deadline` and `response_size_bounded`.

P4. **Inputs pinned across pruning.** A queued or running job holds its block's receipts, header and the MMR nodes it needs until it finishes. Pruning skips data a job holds and removes it afterwards. A job whose inputs were pruned before it was admitted is answered `expired`, which is not corruption.
- Proved by: unit test `prune_during_proof_job` (pruning runs while kind-0 and kind-1 jobs for the oldest retained block are in flight; both proofs verify, or the request is answered `expired` if admitted after the prune).

P5. **Self-check before sending.** The node verifies each proof it builds, exactly as the wallet would, against the header it will send. If a proof built from present, consistent inputs (P2, P4) fails its own check, the stored state is corrupt, and the node halts.
- Proved by: fault-injection test `self_check_failure_halts`.

P6. **Proof-task panics stop the node** (Q7).
- Proved by: `proof_task_panic_exits_process`.

### Sync (Y)

A new or wiped node chooses a finalized header X verified through its certificate (node spec). Nothing it fetches is used until checked against X.

Y1. **State.**
1. **Target.** A peer supplies the canonical root r, the ops root o, an `OpsRootWitness` w and an operation range [s, e). The node checks scheme1(r) = X.`state_root` and `w.verify::<Sha256>(o, r)` (CW `qmdb/current/proof/mod.rs:133-168`). CW's sync engine verifies operations against o only and does not authenticate its target (CW `qmdb/sync/engine.rs:148-152`).
2. **Range and safe start.** The node fetches the operation at e − 1 with a range proof against o, and checks that it is a `Commit` whose floor is at least s. This proves every active operation lies in [s, e). s must also be a multiple of 256 operations, one 32-byte bitmap chunk, so the pruned prefix holds whole chunks.
3. **Replay.** The node runs CW's Current sync to the target (o, [s, e)), within the Limits table. A sync interrupted by a crash resumes through CW's `init_sync` reuse cases with the same target.
4. **Install.** The node recomputes the rebuilt database's canonical root and installs the database only if it equals r. Otherwise the database is discarded, the peer is dropped, and the sync is retried from another peer within the retry limits.
- Proved by: unit tests `sync_rejects_root_not_in_header`, `sync_rejects_bad_witness`, `sync_rejects_unsafe_start` (s above the final commit's floor, and s not chunk-aligned) and `sync_rejects_rebuilt_root_mismatch`; wallet-trust T9 (c).

Y2. **History.** With b the retention boundary at X:
1. A peer supplies the pinned nodes for b, in `Family::nodes_to_pin(b)` order. The node initializes the MMR with `init_sync`, range [b, b] and those pins (CW `full.rs:131-141`, `480`). For b = 0 there are no pins.
2. The node appends the block digests of heights b … X.height − 1, taken from the headers Y3 verifies.
3. Before activation, it checks that the leaf count is X.height and the root is X.`history_root`. Wrong pins or digests fail this check, so the MMR is discarded and the peer dropped.
- Proved by: unit tests `history_sync_appends_retained_suffix` and `history_sync_rejects_bad_pins`.

Y3. **Headers and receipts.** The node backfills the headers of heights b … X.height, newest first. Each is accepted only if its digest equals the next accepted header's `parent`, so the chain hangs from X. It fetches each block's receipts and accepts them only if their BMT root equals that header's `receipts_root`. It fetches the finalizations RT3 keeps (genesis and terminal headers) and verifies each against its committee. Backfill is in responses of at most 256 blocks, within the sync limits.
- Proved by: unit tests `backfill_rejects_broken_parent_chain` and `backfill_rejects_receipts_root_mismatch`.

Y4. **Bootstrap from genesis.** While X.height is within the retention window, b = 0. State then syncs from s = 0, or the node replays every block from the genesis header pinned in the binary through G2. History needs no pins.
- Proved by: unit test `bootstrap_from_genesis`; T13.

### Commonware version (V)

V1. Every vector and size in this spec is produced at `2a4fd93`.

V2. When the pin moves (handshake spec P1), every S4 vector and T9 are re-run. No chain exists yet, so a changed root only regenerates the vectors, with owner approval.

## Corrections to the wallet-trust spec (in this pull request; approved, decision 0024)

- **QMDB bagging:** wallet-trust's scheme 1 listed `Bagging::ForwardFold` for QMDB. QMDB fixes its own root bagging to `BackwardFold` (CW `qmdb/mod.rs:252-258`). The history MMR keeps `ForwardFold`, Kestrel's choice there (H1).
- **Receipt account fields:** the provisional receipt's `sender` and `recipient` are now 32 bytes (decision 0021), so a receipt is 132 bytes.
- **S4 test sizes** (Codex round 1): live consensus runs at admitted sizes, 7 and 19 (consensus spec W1: n = 3f + 1). The 20-member byte targets of T1 are kept with signed wallet fixtures from a 20-member committee, verified by the wallet without live consensus. T2 also asserts that the original signatures and the old non-terminal finalization are gone after one hour.

## Failure handling

| Event | Result |
| --- | --- |
| Applied roots differ from header(a), or match no stored header at restart | Corrupt: the node halts (Q4, G4) |
| A proof built from present, consistent inputs fails its own check | Corrupt: the node halts (P5) |
| A corruption error reported by CW (checksum, missing node, inconsistent log) | The node halts. CW repairs some checksum failures by truncation instead of reporting them (signer spec J4, open finding F1). So after any stop, G4 verifies the committed boundary before the node serves again |
| A panic in a CW invariant check (Q7) | The process exits (P6) |
| Storage configuration ID missing or different | The node refuses to start (Q1) |
| A synced root, witness, range, pin or backfilled item fails its check | Discarded; the peer is dropped and another tried within the limits; after the limits, the sync fails and is reported (Y1–Y3) |
| Invalid, expired or excess proof requests | `invalid`, `expired` or `busy`, before any build (P2, P3) |
| A stale batch after a sibling is finalized | Dropped (Q3) |
| A crash anywhere in G1–G3 | G4 on restart |

## Security argument

Assumptions: SHA-256 is collision resistant; CW's QMDB, MMR and BMT verifiers are sound as pinned; finalized blocks are agreed (consensus spec); CW's checksums detect corruption except as F1 states.

- **One root per state.** Every root-relevant parameter and codec is fixed and checked at open (Q1), and each block is one batch (Q2). QMDB stages by key order, so staging order cannot change the root (wallet-trust S3). Honest nodes therefore compute identical roots.
- **Finalize only what is durable.** Certification waits for full execution, validation and a synced WAL entry (G1). Finalized blocks are applied one at a time in parent order (G2) and published only after commit (G3). A restart verifies the committed boundary before serving (G4).
- **Proofs only from the published tip.** Each proof is checked against the header it is sent with (P1, P5). Requests are checked before any work, and work is bounded (P2–P4).
- **History survives pruning.** Pinned nodes keep the root and the retained proofs (M3). Kind-1 proofs are built at the anchor's size (M4), and in-flight jobs keep their inputs (P4).
- **Sync trusts only X.** The ops root is tied to X's state root through the witness, the range is proved safe, and the rebuilt canonical root is checked again (Y1). History, headers and receipts all hang from X by hashes (Y2, Y3).

## Test plan

S4 runs wallet-trust T1–T12 and adds the tests below, in `crates/execution` (state, history, gates), `crates/wallet` (verifiers, vectors and the signed 20-member fixtures) and `sim/` (scenarios). The node's serving and sync paths are built in `sim/` against CW's deterministic runtime, until `kestrel-node` exists. Live consensus in `sim/` runs at 7 and 19 validators.

| Rules | Tests |
| --- | --- |
| Q1 | `qmdb_config_pinned`, `config_id_mismatch_refuses_open`, `value_bound_on_write`, `value_bound_on_read`, `vectors/state-genesis-root.json` |
| Q2 | wallet-trust T9 (a)–(e), T9 (f) (two translators, sequential and parallel) |
| Q3–Q4 | `speculative_root_equals_applied_root`, `stale_sibling_batch_dropped`, `applied_root_matches_header`, `root_mismatch_halts` |
| Q5 | wallet-trust `state-proof-*` vectors, including one key alone (cyclic span) |
| Q7, P6 | `proof_task_panic_exits_process` |
| G1–G4 | `certify_waits_for_execution_and_wal_sync`, `apply_in_parent_order`, `never_apply_descendant_batch`, `tip_published_after_commit`, `crash_between_wal_qmdb_mmr_publish`; T6's kill-at-release run with real S4 execution |
| M1–M4 | `vectors/history-root.json`, `history_checked_before_append`, `history_count_and_root_after_append`, `history_speculative_equals_applied`, `history_prune_keeps_root_and_proofs`, `history_proof_at_anchor_size` |
| R1–R2 | `vectors/receipts-root.json`, wallet-trust `receipt-proof-*` |
| P1–P5 | `state_proof_matches_served_header` (with concurrent application), `invalid_request_rejected_before_build`, `expired_request_rejected_before_build`, `proof_queue_full_answers_busy`, `proof_job_deadline`, `response_size_bounded`, `prune_during_proof_job`, `self_check_failure_halts` |
| Y1–Y4 | `sync_rejects_root_not_in_header`, `sync_rejects_bad_witness`, `sync_rejects_unsafe_start`, `sync_rejects_rebuilt_root_mismatch`, `history_sync_appends_retained_suffix`, `history_sync_rejects_bad_pins`, `backfill_rejects_broken_parent_chain`, `backfill_rejects_receipts_root_mismatch`, `bootstrap_from_genesis`, T13 |

**T13 Sync from empty storage** (`sim/`, 7 validators):
1. A node with empty storage syncs to a header X past the retention window.
2. It is killed mid-state-sync and mid-backfill, then restarted, and resumes.
3. It then serves a kind-1 proof for the oldest retained receipt, and a tip state proof, that the wallet verifies.
4. The same run is repeated with peers serving a wrong r, a bad witness, an unsafe s, wrong pins and a broken header chain. Each is rejected, and the sync completes from an honest peer.

Pass bar: no data from a rejected peer is installed, and the resumed sync ends with roots equal to X's.

**Measurements S4 reports.** These replace wallet-trust's estimates in its Sizes table:
- the state proof size, present and absent, at 10⁴, 10⁶ and 10⁷ accounts, with keys stored apart and with keys in the leaf;
- T1's total bytes at 7 and 19 validators live, and at 20 from signed fixtures;
- the kind-1 receipt proof at 7 days of blocks;
- proof build time and QMDB disk use at 10⁶ accounts, on the benchmark drive (rested, as the drive note requires);
- the Limits table's final values.

## Open questions

None open. Resolved by the owner on 2026-12-10 (decision 0024):
- **O-S1:** the two `exclusion_proof` panics are invariant checks, reachable only through a CW writer bug or tampering that passes the checksums. They are accepted with no patch and no upstream issue, and a proof-task panic must exit the process (Q7, P6).
- **O-S2:** variable-size QMDB for two record shapes under one root.
- **O-S3:** both wallet-trust corrections approved.

## Changelog

- 2026-12-10: first draft (S4). Pinned-CW findings: QMDB root bagging is `BackwardFold` and fixed; Current proves only against the present root (Q6); `exclusion_proof` panics on an inconsistent log. Wallet-trust corrected for bagging and the receipt's account width.
- 2026-12-10: owner decisions O-S1 to O-S3 (decision 0024).
- 2026-12-10: revised after Codex round 1, which rejected the draft (`prompts/reviews/storage-spec-codex-findings.md`):
  - Y1 authenticates CW's ops root with `OpsRootWitness`, proves a safe start and rechecks the rebuilt root;
  - Y2 rebuilds history from boundary pins plus the retained digests;
  - Y3 and Y4 specify header and receipt backfill and bootstrap from genesis;
  - the G rules add the certification gate, parent-order application, publication after commit and restart checks;
  - M2 checks before and after each append, with `inactive_peaks = 0` throughout;
  - Q1 pins the codecs, genesis and a configuration ID;
  - P2–P4 bound proof work, reject invalid and expired requests first, and pin inputs across pruning;
  - the failure table references F1;
  - Q7 corrects O-S1: invariant checks, no upstream issue, and the process exits on a proof-task panic (owner);
  - T13 is added, the tests named by Codex are added, and V2 is simplified;
  - S4 runs live consensus at 7 and 19, with 20-member signed fixtures.
