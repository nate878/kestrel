# Spec: state and history storage

Status: draft (spike S4), revised after Codex rounds 1 and 2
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
- the certification gate, finalized application, tip publication, restart and catch-up (G1–G5);
- the history MMR behind `history_root` (M1–M4);
- the receipt BMT behind `receipts_root` (R1–R2);
- the retained-block archive that keeps each committed block's header and receipts for proofs (R3);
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
- **WAL**: the node's write-ahead log of the finalized block being committed (G2; decision 0034).
- **Applied height a**: the height of the last block whose state, history leaf and receipts are durably committed. **Published tip**: the block that proof serving and every reader treat as current.
- **Retention boundary b**: the lowest height whose header and receipts a node keeps (wallet-trust RT0, RT1). It is 0 while the chain is younger than the window.
- **Storage boundary record**: the node's single durable record of the height its QMDB and history MMR are committed to, with the roots both must have (G2).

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

**Storage configuration ID:** `H("KESTREL-STORAGE-CONFIG", encoding)`, where the encoding is every root-relevant row above, the history MMR's parameters, the retained-block archive's layout, the WAL entry's layout, what places data on disk (the archive's heights per section, the history journal's nodes per blob, the state log's operations per section, the page size of each paged journal, since CW writes a checksum after every page, and whether compression is on, which CW requires to stay fixed; the bounds stored frames are read and replayed with, so tightening one refuses the directory rather than its frames: the header's version and length, the receipt's width, receipts and changes per block, the WAL entry's bytes, its finalization's bytes and the WAL blocks G4 reads at restart; the boundary record's layout; and Kestrel's storage format version, 4 (1 before the handover's staging marker, Y5 step 0; 2 before R3 kept V2's window; 3 before the state sizes record, Y6.2), which covers everything else Kestrel writes or reads back that no field above derives from the code: partition names, record keys and schemas, the header's field offsets, and the domain tags G4's replay checks. Any change to those bumps the version; node-local, but a directory read with other values is misread), and the CW version string, in a fixed order, length-prefixed. A data directory created before the archive existed, or with other values, therefore has another ID and refuses to open (Q1): it is recreated, never backfilled. It is written into the node's data directory when the databases are created, under key 0 of the configuration partition's CW `Metadata` (`{prefix}-state-config`). A handover writes it under key 1 as its staging marker (Y5 step 0). Neither location ever changes.

### History MMR

A persisted `merkle::full` MMR (CW `storage/src/merkle/persisted/full.rs`), family `merkle::mmr`, hasher `merkle::hasher::Standard<Sha256>` with `Bagging::ForwardFold` (wallet-trust H1). Leaf i is the block digest of height i, added with the hasher's leaf hashing (CW `merkle/hasher.rs:44-47`). `history_root` of the header at height h is its root over leaves 0 … h − 1 with `inactive_peaks = 0`; for genesis, over no leaves. Every history-MMR root and proof uses `inactive_peaks = 0`. QMDB derives its own count and is not configured with one.

### Receipt BMT

CW `bmt::Builder<Sha256>` over the receipt leaf digests in transaction order, built into a `Tree` (CW `storage/src/bmt/mod.rs:85-126`). Receipt proofs come from `Tree::proof(index)` (CW `bmt/mod.rs:223`).

### Retained blocks

A CW `archive::prunable::Archive` (CW `storage/src/archive/prunable/mod.rs`): index = block height, key = block digest, value = `(header bytes, receipts)` in CW's codec with the WAL entry's bounds (header 249–1,024 bytes, at most `MAX_RECEIPTS` receipts). It holds every committed block from its floor f up to the published tip, written by G2 step 4. The floor is a CW `Metadata` record beside it (two checksummed copies): creation writes f = 0, and pruning writes and syncs the new floor before CW prunes, so the durable floor is never above the lowest block held. The floor never decreases. Its translator and section size are node-local and change no root. It is what kind-0 and kind-1 receipt proofs read (R2, wallet-trust RT0, RT1). The WAL keeps only blocks h − 1 and up (G2 step 5), so it is never a source for older blocks. Beside it, the state sizes record, a CW fixed journal (`{prefix}-state-sizes`), holds for each committed height the state log's operation count after that block's commit, a commit boundary by construction (Y6.2). Positions are heights; its origin, the first height it held, is a second key of the archive's floor record; it is pruned with the archive.

### Limits

Testnet constants in the node crate (the sync limits in the execution crate's `state` module), not configuration options. S4 keeps every value. S4's proof-timing measurements cover serial state-proof builds (Measurements S4 reports). Queueing, receipt jobs, the self-check, framing and concurrent commits are M1's to measure with the whole node.

| Limit | Value |
| --- | --- |
| Proof request frame (wallet-trust B1) | at most 128 bytes; a larger frame is dropped by the transport before decoding |
| Proof reply frame (wallet-trust B1) | at most `REPLY_MAX` = 524,288 bytes; CW's network message limit is at least the largest message of any kind |
| Proof requests admitted, all peers together | 200 per second (one token bucket for the whole ingress channel), on top of the per-peer rate |
| Proof request frames waiting to be decoded, all peers together | 256 (CW's channel backlog); frames beyond it are dropped undecoded |
| Proof jobs queued | 64; a request beyond it is answered `busy` |
| Proof jobs running at once | 2 |
| Deadline per proof job, from admission | 2 s; it is then dropped and answered `busy` |
| Receipts per block (bounds one BMT rebuild) | the block byte limit ÷ the smallest transaction (protocol spec) |
| Sync: outstanding requests (CW `max_outstanding_requests`) | 4 |
| Sync: operations per fetch (CW `fetch_batch_size`) | `FETCH_BATCH` = 129, the most whose CW bound fits one sync frame (decision 0053, D-3) |
| Sync: bytes per response | CW's `max_response_size` for `FETCH_BATCH` operations of at most `OP_MAX` = 4,166 bytes (an update with a 4,096-byte value), 1,041,061 bytes, within the sync frame with the resolver's framing |
| Sync: fetch window | 8,192 operations past the contiguous prefix already returned to the engine; a request starting beyond it is held by the source until the prefix catches up |
| Sync: fetched-but-unapplied bytes | at most 64 MiB, and at most (8,192 + 4 × `FETCH_BATCH`) operations, whichever is lower |
| Sync: per-request timeout | 10 s, the resolver's `fetch_timeout` |
| Sync: requests served at once, all peers together | 4 (network C3) |
| Sync: retries | 3 per peer, at most 8 peers per sync attempt; then the sync fails and is reported |
| Headers or receipts per backfill response | 256 blocks |
| Handover span X.height − b + 1, and the retention window (`SPAN_MAX`, Y5 step 8, R3; owner, 2026-12-12) | at most 4,194,304 = 2²² blocks; requested heap below 64 MiB + 96 bytes per block of the larger of this and an earlier attempt's span, beyond Y1's buffers and the state's index |
| Retained-block archive section (node-local; owner, 2026-12-12) | 65,536 = 2¹⁶ heights, a divisor of M2's pruning period P (R3), so a prune at a period start removes whole sections. Under the retention cap (R3), once each period's prune has run, the archive spans at most 68 sections in M2, two files each, besides its two metadata partitions |
| History journal blob and state log section (node-local; owner, 2026-12-12) | 65,536 = 2¹⁶ MMR nodes, or operations, per file. The history holds about two nodes per retained block: about 140 blobs under the retention cap, about 82 at RT1's 7 days at the 250 ms target. The state log's sections grow with its retained operations, not with blocks: after each period's prune at most 3n + 1 operations past the floor for n active keys, plus less than one section (Q8). M-4 observed 40 sections (80 files) for 10⁶ accounts (2 × 10⁶ records) after QMDB's prune of a standalone state. Tests use 4,096 nodes per history blob and 4,096 operations per state log section, as they use 4-height archive sections, so pruning across files is exercised |
| Block contents (G1; from the protocol spec) | header 249–1,024 bytes; at most `MAX_RECEIPTS` = `MAX_TXS` + 1 = 393 receipts, counting the tip receipt; at most 3 × `MAX_RECEIPTS` + 256 = 1,435 state changes, values 1–4,096 bytes; a WAL entry of at most twice the block byte limit (2 MiB) |
| Executed speculative states (G1; decisions 0034, 0037) | the path from the committed block to the newest block a certification executed, whole, and others only while at most 32 are held in all. A cache hit, a committed block's recheck and a refusal leave the cache as it is. Only a block off that path that no cached block builds on is evicted, lowest height first, so every cached block's parent is cached or committed. A certification or commit that needs an evicted one executes it again from the committed tip. Never a reason to refuse certification. The path's layers, with each block's executed form, take about 14.9 MB a block near the cap plus 65 B × d²: the heap held after certification, on executed fixtures, excluding real blocks' decoding and a branch switch's peak (`rebuild_memory_full_blocks` and `rebuild_memory`; decision 0037, measured again in M1 PR 2d1). Its depth is at most the notarized views since the committed block (sim `m1_rebuild_depth`; decision 0034's addendum). Memory under a long stall of finalization is open finding F6 |
| WAL entries read at restart (G4) | at most 3, counted over the whole log: the boundary's parent, the boundary, and either one finalized block above it whose commit had not reached its boundary record or an older entry a stop kept from being pruned. More, two at one height, or a header that does not decode at its section's height, is corruption. Restart decodes at most 6 entries (3 in the replay, h again, and up to 2 when G4 step 5 rewinds), each frame buffered up to its blob's size on disk. One entry is held whole at a time. At most 4 MiB in steady state and 6 MiB during a commit or recovery |

## Rules

### State (Q)

Q1. **One instance, checked at open.** Open refuses a missing or different configuration ID before CW opens any database. Values are checked against `1..=4,096` bytes when staged and by CW's codec when read.
Creation writes the ID last, after genesis, so a creation stopped before its ID is durable leaves nothing that opens. It refuses a directory with an ID (`ConfigIdExists`), a staging marker or a database past its initial commit (`NotFresh`).
Both CW copies of the configuration partition are kept equal: each write is synced twice, and each read that finds a key syncs twice before acting on it, so a copy a stop left behind is rewritten first (decision 0029).
- Proved by: unit tests `qmdb_config_pinned` (the ID changes when any root-relevant parameter changes, including the value bound, which leaves the genesis root unchanged), `config_id_mismatch_refuses_open`, `interrupted_create_never_opens`, `create_refuses_existing_storage`, `create_and_sync_refuse_a_staged_directory`, `config_partition_survives_one_damaged_copy`, `reopened_store_survives_a_stop_between_id_syncs`, `retry_completes_a_marker_in_one_copy`, `create_stopped_between_id_syncs_opens`, `value_bound_on_write` and `value_bound_on_read`; vector `vectors/state-genesis-root.json` (a fixed genesis set → root).

Q2. **One batch per block.** A block's state changes are one batch (wallet-trust S3): each touched key is staged once with its final value or a delete, then the batch is merkleized with the default `merkleize`. The header's `state_root` is scheme1 of that batch's canonical root.
- Proved by: wallet-trust T9 (a)–(e); T9 (f): two translators and both the sequential and the parallel strategy give the same roots.

Q3. **Unfinalized blocks are merkleized, never applied.** A proposer or verifier computes the roots of a block that is not yet finalized from a merkleized batch chained on its parent's batch. When a sibling is finalized instead, its batches become stale and are dropped (CW `qmdb/current/mod.rs:9-23`).
- Proved by: unit tests `speculative_root_equals_applied_root`, `stale_sibling_batch_dropped` and `propose_gives_the_roots_a_block_must_carry` (a proposer's roots on the committed block or a certified parent, written nowhere).

Q4. **Applied state matches its header.** After a block at height a is committed (G2), the applied state's canonical root r satisfies scheme1(r) = header(a).`state_root`. A mismatch is corruption: the node halts.
- Proved by: unit test `applied_root_matches_header`; fault-injection test `root_mismatch_halts`.

Q5. **Absence.** An absent account is proved by CW's `ExclusionProof`, in both forms: the cyclic span between neighbours (one key alone is its own neighbour), and the `Commit` form for an empty database (CW `qmdb/current/ordered/db.rs:134-165`).
- Proved by: wallet-trust vectors `state-proof-*` (absent between neighbours, absent with one key in the database, absent in an empty database), generated by S4 from this instance.

Q6. **Tip state proofs only.** CW's Current proofs authenticate against the present canonical root only (CW `qmdb/current/ordered/db.rs:104-110`). `any::historical_proof` (CW `qmdb/any/db.rs:535`) proves an operation at an older log size, not that a value is current, so it cannot prove a balance. State proofs are served against the published tip only (wallet-trust S2, P1). Payments are proved historically through receipt proofs (wallet-trust H1), never through historical state proofs.

Q7. **The two panics in `exclusion_proof` are invariant checks** (decision 0024). CW's `exclusion_proof` panics, through `unreachable!` and `assert_eq!`, if an empty database's last operation is not a `Commit` with its own floor (CW `qmdb/current/ordered/db.rs:150-160`; unchanged on CW `main`). Neither state can come from disk corruption or network input:
- init rewinds the log to its last `Commit`;
- merkleizing a batch that empties the database sets the commit's floor to its own location (CW `qmdb/any/batch.rs:1447-1481`).

Only a CW writer bug, or tampering that passes the checksums, reaches them. Kestrel accepts this and adds no patch. A panic in the proof-serving task must still stop the node (P6):
- the runtime runs with CW's `catch_panics` off;
- every Kestrel task is spawned through CW's runtime (`Spawner`), never with `tokio::spawn` directly;
- `main` lets the runner's unwind reach it.

Codex confirmed at `2a4fd93` that a CW-spawned task panic then ends the process with status 101, while a raw Tokio task panic exits 0 (CW `runtime/src/tokio/runtime.rs:480-507`).
- Proved by: integration test `proof_task_panic_exits_process` (a test-only hook panics inside a proof job; the node process exits with status 101, and no later request is answered); review against the `CLAUDE.md` code rule on spawning.

Q8. **State pruning (F5; owner, 2026-12-12).** When `prune_retained` prunes for a new period (R3), it first prunes the state to QMDB's sync boundary, its inactivity floor rounded down to a 256-operation bitmap chunk (CW `qmdb/current/db.rs` `prune`, `sync_boundary`), then the archive and the history. A prune stopped part-way is completed by the next call. Right after it, the state log holds at most 3n + 1 operations past the floor for n active keys, some of them inactive (CW `qmdb/floor.rs` `Proportional`), plus less than one section from rounding down to the boundary and to the log's section. A restart opens only that log (decision 0031). M-4 measured QMDB's prune on a standalone state of 10⁶ accounts, not through the store.
- Proved by: unit test `state_log_bounded_across_periods` (the bound after each period's prune; the log's start moves only when the archive's floor does; the store reopens at the same root); sim measurement M-4 (open time at 10⁶ accounts).

### Certification, commit and publication (G)

G1. **Certification gate.** A node answers a block's certification with success only after:
1. it has executed the whole block;
2. it has validated every header root against its own merkleized state batch, staged history leaf and receipt tree;
It writes nothing durable. The block's durability before the finalize vote is marshal's (decision 0034). Its executed state stays in memory (Limits). If an ancestor's state is missing, because it was evicted or lost in a restart, G1 first executes the ancestors from the committed block upward. It takes them from marshal's ancestry, outside the store's task, and holds every unapplied ancestor's layer until the block's roots are computed (execution AP5). It records the ancestors each rebuild executed, a refused one included: a gauge of the most, and a count and an error-level log for a rebuild past the cache (decision 0034's addendum; `rebuild_depth_recorded`, `rebuild_depth_counts_executed_ancestors`). A block whose branch does not descend from the committed block fails certification.

A block is bound before any lookup by its digest: it is this chain's, and its body is the one its header commits to by BV1's `tx_root` and `context_digest` (genesis carries no context bytes). From then on its digest is its only identity (owner, 2026-12-13). Ancestry is read for its headers alone, and each ancestor is bound as it executes. A block whose parent is another chain's is refused, so the rules a call gives are the store's. Its executed form is bounded (Limits) before it is staged.

Any failure answers certification with failure. This gate and marshal's durable copy together are the Finalizing hard rule; the consensus spec's B3 relies on both. A block over the Limits table's block bounds is refused before it is executed; an executed form over its changes, receipts or WAL entry bounds is refused after execution, before it is staged.
- Proved by: unit tests `certify_waits_for_execution`, `certify_rejects_and_writes_nothing` (a bad root, body, value, oversized value, header or parent fails certification and writes nothing), `another_body_under_a_held_header_refused` (another body, or bytes over the block bound, under a cached or committed header; delivered, another body halts), `certify_writes_nothing_durable` (a certified block leaves no WAL entry), `evicted_state_executed_again` (a certification whose parent's state was evicted, or lost in a restart, executes the parent chain again from marshal's blocks), `certified_path_kept_side_branches_capped` (a chain past the cache certifies block by block with no rebuild), `certify_refuses_foreign_branch` and `oversized_blocks_refused`; consensus B3's harness check of marshal's durable copy at certification; T6's kill-at-release run on real S4 execution.

G2. **Finalized application, in parent order, through one boundary record.** The storage boundary record is a CW `Metadata` partition with two checksummed copies. It holds:
- the height h being committed;
- the block digest;
- the expected canonical state root r_h, where scheme1(r_h) = header(h).`state_root`;
- the expected history MMR leaf count h + 1 and root m_{h+1}, which G1 computed for block h from its staged append (M2).

When block h is finalized, and only once h − 1 is fully committed, the node:
1. writes and syncs h's WAL entry (kind 0: header, changes and receipts; execution spec, WAL entry), executing h again first if its state was evicted (G1), then writes and syncs the boundary record for h. The record is the commit point, and nothing is applied before it;
2. appends h's digest to the history MMR, syncs it, and checks the leaf count h + 1 and root m_{h+1};
3. applies h's state batch alone, never a descendant's batch (applying a descendant would apply pending ancestors implicitly), commits QMDB durably, and checks the root r_h;
4. writes h's header and receipts to the retained-block archive at index h under its digest, and syncs it (R3), then appends h's state size, its log's operation count, to the state sizes record, synced (Y6.2);
5. publishes h (G3), then drops WAL entries below h − 1, which G4 no longer needs.

A block finalized ahead of its parent waits in marshal, which delivers in height order (G5). During steps 1–5, readers stay on the published view of h − 1. The store has a single owner: G2 takes it exclusively, and proof inputs are read only by borrowing it between commits (P1, P4), so no proof is built against a store that is past the published tip. The published-tip handle is the only state shared with readers, behind its own lock (G3). Receipt and history proofs are built at the published tip's size (M4), so a leaf appended in step 2, or a block archived in step 4, is never served before step 5.
- Proved by: unit tests `apply_in_parent_order` (a block delivered ahead of its parent is refused as a gap, and each commits once delivered in height order), `never_apply_descendant_batch`, `readers_stay_on_published_view`, `wal_keeps_only_what_restart_needs` and `archive_holds_every_committed_block`; fault-injection test `wrong_applied_history_root_halts` (step 2's check).

G3. **Publication after commit.** The published tip moves to h only after G2's steps 2, 3 and 4 have succeeded. No proof, RPC answer or local reader ever sees state that is not committed, and the tip never moves backward.
- Proved by: unit test `tip_published_after_commit`.

G4. **Restart: recover the stores to the boundary.** Before a node reopens for service after any stop, it reads the boundary record for h and h's WAL entry, whose receipts must give its header's receipts root or the node halts as corrupt, and:
1. opens the history MMR whole with CW's `init`, which recovers a torn tail to the last complete leaf and truncates nothing complete. With h leaves, it re-appends h's digest from the WAL. It then requires leaf count h + 1 and root m_{h+1}. Any other count is corruption, including more than h + 1: no G2 step writes a leaf past the record, so a complete one is evidence of an inconsistent store and is never truncated away;
2. opens QMDB, whose init selects its last committed batch. QMDB commits after the record (G2 step 3), so it is never past h, and CW's bounded reopen (`init` with a maximum size, `qmdb/current/mod.rs:455`) is not needed. A root of r_h means it is done. A root whose scheme1 equals header(h − 1).`state_root` means it re-applies h's batch from the WAL and requires r_h. Any other root means corruption. If h's WAL entry is a synced boundary entry (Y5), the state must already be at r_h: that entry is never re-applied, and any other root is corruption;
3. opens the retained-block archive and its floor f. A missing floor record, or f above h − 1 (above 0 at genesis), is corruption, since R3 always keeps the tip's parent. An entry above h is corruption: no G2 step writes one before its boundary record. An existing entry at h must be stored under the record's digest (CW `has_at`) and hold h's header and receipts exactly as h's WAL entry does, or the node halts as corrupt. A missing entry at h (a stop before G2 step 4 finished) is rewritten from h's WAL entry, which the WAL still holds. The archive must then hold every height from f through h, checked on CW's in-memory index without reading values: any hole is corruption, since every block below h was archived and synced before h's boundary record was written. The state sizes record must end at h with the state's size, or just below h, where h's is appended, and must reach down to its recorded origin (0, or a handover's X) or f, whichever is higher; anything else, a lost oldest blob included, is corruption;
4. drops WAL entries below h − 1, finishing G2 step 5 if a stop cut it short;
5. checks and removes a WAL entry at h + 1, a finalized block whose commit stopped before its boundary record. It must decode and name h's block as parent, or the node halts as corrupt. Its removal is synced before anything is appended, and marshal delivers the block again (G5). Any entry above h + 1, or a synced boundary entry above h, is corruption, since no G2 step writes one;
6. takes nothing from consensus. Every finalized block above h, and every duplicate in G5's acknowledgement window, reaches storage only through marshal's `Update::Block` and G5;
7. publishes only then.

The boundary record is written before any store moves, and the stores then move in a fixed order: history MMR, QMDB, retained-block archive, then publication and WAL pruning (G2 steps 2–5). So any crash leaves each store at h − 1 or h, and restart always completes. A missing or unrecoverable store state (an MMR at neither h nor h + 1 leaves, or a QMDB root at neither h − 1 nor h) halts the node as corrupt, as does any corruption error a CW store reports (Failure handling).
- Proved by: crash tests `crash_between_wal_qmdb_mmr_publish` (a crash before and after the WAL write and each of G2 steps 1–5, with consensus reporting the block finalized), `crash_between_store_syncs_restarts` (a crash after the MMR sync and before the QMDB commit) and `torn_writes_inside_syncs_restart` (the sync of the WAL append, the boundary record, the MMR append, the QMDB commit or the archive write fails, and the crash keeps a random prefix of its unsynced writes). Each restart succeeds and ends at a consistent published tip with no finalized block lost, and the archive holds exactly the committed blocks, nothing above the tip; the torn cases include a first write into a new archive section. Unit tests `restart_halts_on_stores_off_the_boundary` (a boundary record whose state root, history root or height neither store can reach), `restart_halts_on_history_ahead_of_boundary` (a complete MMR leaf past h + 1), `restart_removes_an_uncommitted_entry` (a crash during the removal, then redelivery, leaves exactly one entry), `restart_halts_on_wal_entry_past_h_plus_one`, `interrupted_removal_reopens`, `restart_takes_nothing_from_consensus`, `restart_before_pruning_resumes_it`, `malformed_wal_frame_is_corrupt`, `boundary_record_with_both_copies_damaged_halts`, `restart_reads_up_to_the_replay_bound` (a second h + 1, or an h + 1 beside an unpruned older entry, halts), `restart_halts_on_two_entries_at_one_height`, `restart_halts_on_malformed_wal_parent` (with the state already at h), `restart_checks_wal_receipts_before_the_archive` (a checksummed frame at h with other receipts halts before the archive's missing entry is rewritten), `restart_rewrites_missing_archive_entry`, `restart_halts_on_archive_ahead_of_boundary`, `restart_halts_on_wrong_archive_entry` (another block under either digest, and h's own bytes under another digest), `restart_halts_on_archive_hole`, `restart_halts_on_sizes_record_missing_its_oldest_blob` and `pre_archive_directory_refused` (exactly the bound opens; one more block halts). The corruption classifier is unit-tested variant by variant (`runtime_variants`, `journal_variants`, `metadata_variants`, `archive_variants`, `merkle_variants`, `qmdb_variants`, `store_errors_follow_the_classifier`): data present but wrong is corruption, including a journal blob with a malformed section name and, in the archive, a value frame shorter than its index says; a pruned or out-of-range request and an I/O fault are not, and an archive lookup outside the retained range returns nothing.

G5. **Catch-up: a delivered finalized block.** Consensus's marshal delivers every finalized block in height order, from its durable store, fetching missing ones from peers, and waits for the application's acknowledgement (CW `marshal::Update::Block`). The node passes each delivered block to storage and acknowledges it only once storage succeeds. Storage, with committed height h:
1. answers success again, changing nothing, for a block at a height in [h.saturating_sub(`max_pending_acks`), h] whose body passes G1's check and whose digest is the committed one there, from the retained archive. Marshal can deliver again up to `max_pending_acks` blocks it had dispatched but whose acknowledgements it had not yet synced; M1 sets 4 (decision 0034). A different block at such a height contradicts finality, and the node halts as corrupt. A block below the window is corruption;
2. refuses a block above h + 1 from its header alone, before its body is checked (a gap; marshal delivers in order);
3. for a block at h + 1: halts as corrupt if its parent is not the committed block; otherwise certifies it through G1 unless its executed state is cached, then commits it through G2 and G3. A finalized block that fails G1's body check or its other checks halts the node as corrupt (execution BV3).

A crash before the acknowledgement is safe: marshal delivers the block again after restart, and storage answers it under step 1 or certifies and commits it under step 3. In M1, `kestrel-node` wires marshal's `Update::Block` handler to this rule. When peers have pruned the blocks it needs, the node syncs state through Y1–Y4 instead.
- Proved by: unit tests `deliver_commits_in_height_order_and_is_idempotent`, `deliver_duplicates_in_ack_window` (each committed block in the window is answered again with nothing changed; a sibling there, or a block below it, halts) `deliver_after_crash_before_ack` (a stop after the WAL write and after publication) and `delivered_payload_checked_against_its_roots` (an executed block's other changes or receipts halt before the WAL, and again after a restart), `redelivery_after_prune_keeps_the_window` (also after a prune that removes the section below the window), `delivery_refuses_a_gap_before_its_body` (a gap with another body is refused) and `handover_opens_at_x` (the window at X answered again); the `BeforeWal` case of `crash_between_wal_qmdb_mmr_publish` (a finalized block whose WAL entry was not written is delivered again by marshal and committed); sim scenario `s4_offline_member_catches_up` (every member executes each block marshal delivers before acknowledging it; a member started late, and one killed after committing a block but before acknowledging it, reach the reference executor's headers and roots, and the unacknowledged block is delivered again).

### History (M)

M1. **Root.** `history_root` is computed as in State and formats.
- Proved by: vector `vectors/history-root.json` (roots for 0, 1, 2, 3, 7 and 64 leaves).

M2. **Append with checks before and after.** When certifying block h (G1), the node checks that the MMR, with any unfinalized ancestors staged, holds exactly h leaves with root header(h).`history_root`. It then stages h's digest and records the staged leaf count h + 1 and root m_{h+1}. G2 writes m_{h+1} into the boundary record and checks the applied MMR against it, so the post-append check never waits for a successor header. The digest is appended once. Unfinalized leaves live in a merkleized batch chained on the persisted MMR (CW `merkle/persisted/full.rs:83`, `909-923`), and are applied only by G2.
- Proved by: unit tests `history_checked_before_append`, `history_count_and_root_after_append` and `history_speculative_equals_applied`.

M3. **Pruning keeps the root.** A node prunes leaves below s, the pruning-period boundary at or below min(b, published tip), with `prune`, together with the archive and at most once per period (R3), which keeps the pinned nodes the root and proofs need (CW `full.rs:789-809`). The root is unchanged, and every retained leaf still has a proof.
- Proved by: unit test `history_prune_keeps_root_and_proofs`; wallet-trust T9 (d).

M4. **Proofs at the anchor's size.** A kind-1 receipt proof is generated with `historical_proof(leaves = A.height, loc = header.height)` (CW `full.rs:946`), so it verifies against `A.history_root` even if the node's MMR has grown since.
- Proved by: unit test `history_proof_at_anchor_size`; wallet-trust T2.

### Receipts (R)

R1. **Root.** `receipts_root` is the BMT root over the block's receipt leaf digests in transaction order. An empty block has the BMT root of zero leaves (wallet-trust, Receipt).
- Proved by: vector `vectors/receipts-root.json` (0, 1, 2, 3 and 1,000 leaves).

R2. **Proofs.** A receipt proof's branch is `Tree::proof(index)`, rebuilt from the block's stored receipts when served; the tree is not stored. The rebuild is bounded by the receipts-per-block limit.
- Proved by: wallet-trust vectors `receipt-proof-*`; T8.

R3. **Retained blocks.** Every committed block's header and receipts are in the retained-block archive from G2 step 4 until pruning (State and formats). The node runtime supplies b from its retention rule (wallet-trust RT0, RT1). Storage first raises b to at least tip + 1 − `SPAN_MAX`, where tip is the published tip, so b … tip is at most `SPAN_MAX` heights (owner, 2026-12-12). It also lowers b to at most tip − 12,000 (0 near genesis), so it always keeps V2's window, whose headers a block's V2 walk reads (execution V2), and with it G5's acknowledgement window and the tip's parent (owner, 2026-12-13): a syncing node's range b … X.height − 1 (Y2) is never empty, even after a halt longer than the window. `retention(b, tip, Kept::V2)` gives both; a smaller window (`Kept::for_tests`) exists only in unit tests and under `test-utils`, which CI's `release_has_no_test_utils` keeps out of the node's and the CLI's release builds. When it raises b, `prune_retained` reports it (`Retention::capped`), and the node raises an alarm (M1: logged at error level and counted in a metric): the window holds more than `SPAN_MAX` heights, so the node may keep less than the window asks. A node syncing to X takes b = `retention(b, X.height, Kept::V2)`, from the same rule at X, so its span is at most `SPAN_MAX` (Y5 step 8), and every honest node whose published tip is X holds b … X. That needs the rule's b never to decrease as the tip grows, as a fixed window over increasing header timestamps gives, so no node pruned above it at an earlier tip. A change that widens the window (RT1's 7 days plus 1 hour from M4, after RT0's hour) must keep that property, and how a syncing node learns b at X before its backfill is the node's (STATUS). Storage then rounds b down to s, a multiple of the pruning period P (owner, 2026-12-11). From M3, P is the epoch length L, so s is an epoch boundary, first(e) (wallet-trust, L). M2 runs a single epoch, so there P is a fixed stand-in of 2¹⁸ = 262,144 heights: about 18 hours at the 250 ms target, about 6 days of 2 s idle heartbeats. It prunes the archive (raising the durable floor to s first, then CW's `prune(s)`, which keeps the rest of s's section if s does not start one) and then the history MMR below s (M3), each only if it still holds data below s. So both stores prune at most once per period, a repeated call finishes a prune that was interrupted between them, and every block from s up is kept, including the newest and its parent; when b is above tip − 12,000, the blocks from that height's period start are kept, not pruned. Blocks are therefore kept for up to one period beyond b, and from M3 up to one archive section more: up to about 8 days instead of RT1's 7 days plus 1 hour from M4, and RT0's one hour is a minimum. In all, once the prune for the tip's period has run, the archive holds at most `SPAN_MAX` + P − 1 heights, and from M3 up to 65,535 more, since CW keeps the rest of s's section. In M2, where s starts a 65,536-height section, that is at most 68 sections, so 136 section files besides its metadata (F4, STATUS); from M3, with P = L, at most ⌈(`SPAN_MAX` + L − 1) / 65,536⌉ + 1 sections. Pruning once per period bounds an upstream issue: on each prune CW's persisted MMR adds an entry for every peak it pins that it had not pinned before, and never removes the old ones (CW `merkle/persisted/full.rs` `update_metadata`; finding F3, STATUS; upstream issue `docs/research/cw-persisted-mmr-pins-issue.md`). In M2, where every s is a multiple of 2¹⁸, the history MMR's pin metadata grows by about one entry per period, without patching CW: about 480 a year at the 250 ms target, more if blocks come faster, since the period is in heights. From M3, a prune at an epoch boundary pins the peaks of first(e) not pinned before, which depends on L, so that bound is derived when L is fixed (STATUS). An interrupted prune, in either store order, leaves each store at its old or new boundary; restart accepts both (G4) and the next prune completes it. A put below CW's pruned floor stores nothing (CW), which no G2 step does, since the floor never passes the tip. Pruning the archive changes no root.
- **V2's floor (owner, 2026-12-13):** a block's V2 walk reads committed headers down to 12,000 heights below it, and one missing there is corruption, so R3 keeps them; a handover's b keeps them at X (Y2). Proved by: unit tests `retention_keeps_v2_window` and `handover_keeps_v2_window`.
- Proved by: unit tests `retention_capped_at_span_max` (b is raised to tip + 1 − `SPAN_MAX` and reported, one height below the cap and at it; nothing is raised while the chain is shorter than `SPAN_MAX`; b above tip − 4 is lowered to tip − 4 under a test's 4-height window, and stays 0 near genesis), `redelivery_after_prune_keeps_the_window` (after a prune past the tip, and a restart, each block in G5's window is answered again), `prune_retained_applies_the_cap` (a store with a smaller cap for the test: b below it is raised and reported, the archive is pruned at the period start below the cap, and the store reopens), `qmdb_config_pinned` (the sizes, page sizes, compression, read and replay bounds and record layouts that place or read data on disk are in the ID; the archive's section divides M2's P; the history's blob and the state log's section are 2¹⁶ items, and the format version is 4), `restart_halts_on_floor_at_h` (a floor raised to h is corruption), and `qmdb_config_pinned` also covers the format version, `archive_holds_every_committed_block`, `archive_pruned_at_retention_boundary`, `archive_pruned_to_the_tips_parent` (b past the tip, where tip − 4 starts a section: the archive keeps tip − 4 … tip; reopen and extend), `repeated_pruning_bounds_history_pins` (pruning requested after every block writes at most one pin entry per period passed, plus one; tests use P = 8) and `interrupted_prune_reopens` (floor only, archive before history, history before archive).

### Serving proofs (P)

P1. **One state, one header.** A state proof is built against the published tip, in one step that G3 cannot interleave with. It is sent with that tip's header, whose `state_root` is scheme1 of the root the proof was built against. The store is single-owner: reads borrow it and G2 owns it, so this one step is a read of the store (`Store::state_inputs`), which returns the tip's header bytes, the canonical root and the present-value or absence proof together.
- Proved by: unit test `inputs_at_published_tip_across_commit` (inputs taken while the next block is certified but not finalized are at the tip, and still verify after it commits); `kestrel-node` test `state_proof_matches_served_header` (wallet-trust S2), run while blocks are applied concurrently.

P2. **Ingress bounded before decoding; requests checked before any lookup.** In this order:
1. Frames wait in CW's bounded mailbox for the proof channel, which all peers share (network C2). A frame over 128 bytes is dropped undecoded when Kestrel takes it from the mailbox.
2. An aggregate token bucket admits at most 200 per second across all peers, on top of the per-peer rate. Frames beyond either are dropped undecoded.
3. An admitted frame is decoded exactly (wallet-trust, Proof request and reply; B1). It is checked only against values held in memory: the retention boundary b and the published tip's height. A frame shorter than 5 bytes or of another version is dropped unanswered (it has no `id` to answer). Any other malformed frame is answered `invalid`, and a height outside [b, tip] `expired`.
4. Only then is it queued as a job (P3).

Every storage lookup, including the receipt count and index bound (answered `invalid` from inside the job), happens inside a job.
- Proved by: unit tests `oversized_frame_dropped_undecoded`, `aggregate_rate_limits_all_peers` (many peers, each under its own rate, together held to the aggregate), `invalid_request_rejected_before_queue`, `expired_request_rejected_before_queue` and `no_lookup_before_admission`.

P3. **Bounded work.** Proof jobs obey the Limits table: a bounded queue, two builders, a per-job deadline, and at most one proof per request. Each response is checked against wallet-trust B1's size bound before it is sent. Requests are also rate-limited per peer on the public-node ingress channel (design, Networking).
The node shares its store behind an async read-write lock (CW's re-export of Tokio's): a commit takes it exclusively, a job holds the read lock only for its one input read, and building and checking a proof happen after it is released. Ingress holds no store, only the published-tip handle. A job's deadline is checked when a builder takes it, against the runtime's clock (CW `Clock::current`, wall time); a clock that went backwards since admission counts as late (owner, 2026-12-12). A response over B1's bound is never sent; it disables the proof service like a failed self-check (P5).
- Proved by: unit tests `proof_queue_full_answers_busy`, `proof_job_deadline`, `backwards_clock_counts_as_late` and `response_size_bounded`; `expired_then_success_same_node` (a block above the tip is `expired`, then, once committed, the same request to the same node is served and verified, with a kind-1 request and an index past the block's receipts answered `invalid` from inside the job).

P4. **Inputs pinned across pruning.** When a job starts, it copies its inputs out of the store in one read at the published tip t (`Store::receipt_inputs`): t's header bytes as the anchor (for t itself, the block's own header), the requested block's header bytes and receipts from the retained-block archive, and, below t, the history MMR's proof at size t (M4). The job owns these copies until it finishes, so pruning or a commit afterwards cannot change or remove them; nothing is pinned inside the store. A block above t, below the archive's floor and no longer held, or whose MMR leaf is pruned, is answered `expired`, which is not corruption. A block from the floor through t that the archive does not hold is corruption (R3). The history MMR checks a kind-1 request against its retained window (the oldest retained leaf, the requested anchor size and its own size) before building anything, and reports a leaf CW finds pruned or out of range (`ElementPruned`, `RangeOutOfBounds`) as unavailable. Both are answered `expired` ("not available"); neither stops the node.
- Proved by: unit tests `receipt_inputs_at_published_tip` (kind 0 at the tip, kind 1 below it, `expired` above it), `prune_during_proof_job` (inputs for a kind-0 and a kind-1 receipt job and for present and absent state proofs are taken, then the block is pruned and more blocks commit; every set still verifies against its own anchor, and a request after the prune is answered `expired`), `inputs_at_published_tip_across_commit`, `missing_retained_block_is_corrupt` (fault injection: the archive missing the floor's block or the tip's) and `history_proof_unavailable_outside_window`.

P5. **Self-check before sending.** The node verifies each proof it builds, exactly as the wallet would, against the header it will send. If a proof built from present, consistent inputs (P2, P4) fails its own check, its reply is over B1's bound, or its reply's finalization does not name the anchor it is sent with (decision 0052), that job gets no reply and the node **disables its proof service** (owner, 2026-12-11). It logs a loud alarm, and every other job is answered `busy`: later requests at ingress, jobs still queued when a builder takes them, and a job another builder is building, whose reply is replaced by `busy` if the flag is set when it is about to be sent (the flag is re-checked immediately before sending, without a lock; owner, 2026-12-12). A reply sent in the moment between that check and the send already passed its own self-check, and the wallet verifies every proof independently. The node keeps validating. The node does not stop: such a failure is as likely a deterministic bug in building or checking a proof as corruption, and one wallet request must not be able to stop every validator at once. Genuine storage corruption is still caught, and stops the node, by the store's own checks: at commit (G2), at restart (G4) and on every input read (P4, R3). A store error while a job reads its inputs still stops the node: the service stops accepting requests (they are answered `busy`), stops both builders and waits for them to end before `Service::run` returns the error, so no builder keeps serving (owner, 2026-12-12). Re-enabling the service takes a restart.
- Proved by: unit test `bundle_finalization_names_the_anchor` (a finalization naming another block, or one that does not decode, sends nothing and disables serving); fault-injection tests `self_check_failure_disables_proof_service` (a receipt altered after the read: that job gets no reply, queued and later requests are answered `busy`, the service keeps running and the store still commits), `disabled_while_building_answers_busy` (the flag set while a job is being built: the job's proof is replaced by `busy`) and `store_error_stops_builders` (a store error while reading inputs: `run` returns it only after both builders end, and later requests are answered `busy`), and `self_check_rejects_altered_inputs` (receipt and state inputs, present and absent). The self-check uses the wallet's own decoder and verifier (`kestrel-wallet`).

P6. **Proof-task panics stop the node** (Q7).
- Proved by: `proof_task_panic_exits_process`: builders are runtime tasks, and with CW's `catch_panics` off (the default), a builder's panic reaches the runtime's root, so the node process exits.

### Sync (Y)

A new or wiped node chooses a finalized header X verified through its certificate (node spec). Nothing it fetches is used until checked against X.

Y1. **State.**
1. **Target.** A peer supplies the canonical root r, the ops root o, an `OpsRootWitness` w and an operation range [s, e). The node checks scheme1(r) = X.`state_root` and `w.verify::<Sha256>(o, r)` (CW `qmdb/current/proof/mod.rs:133-168`). CW's sync engine verifies operations against o only and does not authenticate its target (CW `qmdb/sync/engine.rs:148-152`).
2. **Last commit and safe start.** The node fetches the operation at e − 1 with its proof and verifies it with QMDB's `ProofExt::verify` against o (CW `storage/src/qmdb/verify.rs:27-38`). It requires:
   - the proof's leaf count is exactly e;
   - the operation is a `Commit` whose floor satisfies s ≤ floor < e. This proves every active operation lies in [s, e);
   - s is a multiple of 256 operations, one 32-byte bitmap chunk, so the pruned prefix holds whole chunks.
3. **Replay, within a fetch window.** The node runs CW's Current sync to the target (o, [s, e)) within the Limits table. Kestrel's sync source holds any request that starts more than 8,192 operations past the contiguous prefix it has already returned to the engine, until that prefix catches up. The prefix is measured from the lowest operations request the engine has made: its journal tip when the sync started or resumed, since a resumed sync already holds operations past s. While a boundary request at s is outstanding, the prefix is s. On a fresh sync the engine applies nothing before it holds the operation at s; a resumed sync, which applies from its own tip, is only held back until that one answer. CW asks for the boundary whenever s > 0 and the pinned nodes are not yet held (CW `engine.rs:370-383`, `577-584`). A response of the wrong kind, or with more operations than its request asked for, is refused before it counts toward the prefix. CW's engine asks for the next gap past its journal tip (CW `qmdb/sync/engine.rs:366-417`), so the gap at the prefix is always among the outstanding requests and progress continues. Short valid batches cannot widen the window. Fetched-but-unapplied operations therefore never exceed the Limits table's operation and byte caps. A sync interrupted by a crash resumes through CW's `init_sync` reuse cases with the same target.
4. **Install.** The node recomputes the rebuilt database's canonical root and installs the database only if it equals r. Otherwise the database is discarded, the peer is dropped, and the sync is retried from another peer within the retry limits; a failure to discard it is a local storage error (Y1.5). The state sync does not record the storage configuration ID (Q1): the handover (Y5) records it last, once every store is in place. So an interrupted sync or handover leaves a directory that does not open, and is resumed by syncing again.
5. **Peers.** A failed or timed-out request spends one of the peer's 3 retries; past them, or on any refusal in 1–4, the peer is dropped and the next is tried, never as corruption. A local storage error stops the sync and drops no peer.
   The journal's applied run from s stays for the next peer at the same s, less the undurable tail CW can lose (at most two sections, a property of CW's journal, `journal/contiguous/variable.rs:6-12`). Verified replies past that run are lost with the attempt; another s may be refetched (CW `qmdb/sync/journal.rs:21-33`), and a mismatch in 4 discards the whole database.
- Proved by: unit tests `sync_rejects_root_not_in_header`, `sync_rejects_bad_witness`, `sync_rejects_last_commit` (wrong leaf count, not a `Commit`, floor below s, floor at or above e), `sync_rejects_unaligned_start`, `sync_fetch_window_bounded` (a peer answering the engine's tip request, or its boundary request, just before the timeout and every other request at once with short valid batches; measured at the peer, an upper bound on what CW holds fetched but unapplied never exceeds the caps, while CW's sync from the same peer without the window exceeds them), `op_max_bounds_every_operation`, `sync_rejects_rebuilt_root_mismatch` (4: the database is discarded; a failed removal is a local error), `faulty_peers_dropped_and_next_tried` (an invalid operation proof, wrong pinned nodes, a failing and a stalled peer, an over-long batch, a response of the wrong kind), `peer_dropped_after_its_retries`, `sync_fails_after_peer_limit`, `sync_resumes_after_interruption` (the half-synced directory does not open as state), `next_peer_resumes_verified_progress` (5: the next peer at the same s reuses applied operations) and `local_storage_error_stops_sync` (5: no peer dropped); wallet-trust T9 (c), as `synced_state_matches_reference`.

Y2. **History.** With b the retention boundary at X:
1. **X.height = 0** (genesis): the MMR is empty, b = 0 and no pins are fetched. It goes through CW's `init_sync` over 0..1, which replaces any boundary and pins an earlier attempt persisted, even a boundary ahead of the journal. If a leaf is still held, the MMR is destroyed and synced again, as in Y2.3. No leaf is appended.
2. **Otherwise b ≤ X.height − 12,000** (0 near genesis), since retention keeps V2's window (R3); `Handover::begin` refuses any other b before anything is written. A peer supplies the pinned nodes for b in `Family::nodes_to_pin(b)` order, or none for b = 0. The node calls `init_sync` with the non-empty range b..X.height and those pins (CW `full.rs:123-142`, `480`). It then appends the block digests of heights b … X.height − 1, taken from the headers Y3 verifies.
3. **Before activation,** it checks leaf count X.height and root X.`history_root`. Wrong pins or digests fail this check, and the MMR is discarded and the peer dropped. The node's own inputs are checked before CW sees them: b < X.height within CW's location range (or b = 0 at genesis), and exactly the X.height − b digests of b … X.height − 1, counted as they are appended in bounded chunks (a short suffix, or any digest past it, is refused after at most one extra is read). Getting these wrong is the node's mistake, refused without dropping the peer. The pins' count is checked against `nodes_to_pin(b)` before any storage is touched, and a wrong count, or pins for genesis, also drops the peer. None of these is corruption. Nothing an earlier attempt left is reused: if CW's `init_sync` finds leaves past b, that MMR is destroyed and synced again, so every MMR is built from the pins alone. A reused tip would come from held peaks, under which a wrong pin of the right count passes the root check and breaks later proofs. With the count checked and nothing reused, every error CW reports, `MissingNode` included, is local: it stops the sync without dropping the peer.
- Proved by: unit tests `history_sync_genesis_empty`, `history_sync_appends_retained_suffix`, `history_sync_rejects_bad_pins`, `history_sync_never_reuses_earlier_leaves` (a wrong pin under an earlier sync's peak, and another chain's leftovers), `history_sync_after_interrupted_sync`, `history_sync_after_boundary_ahead_of_journal`, `history_sync_refuses_bad_bounds`, `history_sync_takes_exactly_the_suffix`, `history_sync_short_suffix_stays_short`, `history_sync_in_chunks_takes_exactly_the_suffix`, `history_sync_long_slice_is_applied_whole` and `history_sync_local_error_is_not_the_peers`.

Y3. **Headers, receipts and finalizations.** The node backfills the headers of heights b … X.height, newest first. The first must be X itself, by its digest. Each one after it is accepted only if its digest equals the `parent` the header before it names and its height is one below that header's, so the chain hangs from X. It fetches each block's receipts and accepts them only if their BMT root equals that header's `receipts_root`. X carries its own finalization (Y5 step 4); M1 fetches none below X (decision 0053, D-4).

Backfill is in responses of 1 to 256 blocks, within the sync limits, each accepted whole or not at all. A block with more receipts than a block can hold, or a block below b, is refused. Any refusal drops the peer and is never corruption.
- Proved by: unit tests `backfill_accepts_chain_down_to_floor` (including a response that crosses b after a valid prefix), `backfill_rejects_broken_parent_chain`, `backfill_rejects_wrong_height` and `backfill_rejects_receipts_root_mismatch`.

Y4. **Young chains.** While R3's b at X is 0, b = 0 and history needs no pins (Y2). State still syncs by Y1 from whatever start s the peer's pruning gives. s = 0 is not required, and the node never requires operations, signed blocks or finalizations that RT0–RT3 let honest peers prune. Replaying every block from the binary's genesis header through G2 is allowed only while peers still serve every block. When they don't, the node falls back to Y1.
- Proved by: unit test `young_chain_sync_does_not_need_pruned_data`; T13.

Y5. **Handover** (decisions 0027, 0029). With X verified and b = `retention(b, X.height, Kept::V2)` (R3), `Handover` fills each store, then writes the configuration ID last.
0. **Staging marker.** `begin` refuses a directory with an ID, then reads the marker (key 1 beside the ID, Q1). This binary's ID: leftovers are reused as steps 2 and 6 allow. Another ID: the partitions below are removed whole and unread, the marker's last. No marker: `NotFresh` if any of them holds a blob. Each removal is durable before the next, and a missing partition counts as removed. Unless it was this binary's, the marker is then written (Q1) before any write to the data stores; it stays after the ID. `State::sync`, called only by the handover, refuses another binary's marker before opening the state.
   - Partitions, after the node's prefix: `-state-merkle`, `-state-log_data`, `-state-log_offsets`, `-state-log_offsets-blobs`, `-state-log_offsets-metadata`, `-state-grafted`, `-archive-sections`, `-archive-keys`, `-archive-values`, `-archive-floor`, `-history-nodes`, `-history-nodes-blobs`, `-history-nodes-metadata`, `-history-pins`, `-state-sizes`, `-state-sizes-blobs`, `-state-sizes-metadata`, `-wal`, `-boundary`, then `-state-config`.
   - Proved by: `handover_discards_another_formats_leftovers`, `handover_removes_every_leftover`, `stale_marker_outlives_every_leftover`, `stale_marker_survives_failed_syncs`, `handover_refuses_unmarked_data`, `config_partition_survives_one_damaged_copy`, `retry_completes_a_marker_in_one_copy`, `create_and_sync_refuse_a_staged_directory`.
1. **State:** `sync_state` syncs by Y1 to X's `state_root` in the handover's own directory; `finish` before it is refused, before any write.
   - Proved by: `handover_refuses_steps_out_of_order`, `handover_drops_bad_peers_and_goes_on`.
2. **Archive:** `begin` writes and syncs the floor b; each response Y3 accepts is written and synced before the next is requested. A held run k … X.height with floor b, X's digest at the top and no hole resumes at k − 1; anything else in the archive is destroyed.
   - Proved by: `handover_crash_at_each_step`, `handover_restarts_with_another_x`.
3. **History:** Y2 from the pins at b, their count checked before the archive is read, and the digests of b … X.height − 1 read from the archive in bounded chunks; then X's leaf. The state sizes record is then replaced by one that starts at X with X's state size, its origin X recorded first (Y6.2).
   - Proved by: `handover_opens_at_x`, `handover_drops_bad_peers_and_goes_on`.
4. **WAL:** removed unread; then X's synced entry is written and synced. It is kind 1: X's header, receipts and verified finalization, in CW's codec, with no changes (execution spec, WAL entry). A finalization that does not name X is refused before anything is written. Each start passes the finalization to marshal and Simplex (execution AP6).
   - Proved by: `handover_replaces_the_whole_wal`, `finish_refuses_a_finalization_of_another_block`, `synced_entry_at_the_finalization_bound`.
5. **Boundary record** for X: its digest, the synced root r, X.height + 1 history leaves and the history root. The state, archive, history, WAL and boundary record are each durable before step 6.
   - Proved by: `handover_opens_at_x`, `handover_crash_at_each_step`.
6. **Configuration ID,** last (Q1). Before it the directory refuses to open, and the handover is redone; after it, `begin` refuses the directory.
   A redo under this binary's marker reuses the state's journal as Y1.5 allows and the archive's held run if step 2 accepts it, rebuilds the history (Y2.3), and rewrites the WAL and boundary record.
   - Proved by: `handover_crash_at_each_step`, `handover_torn_writes_restart`, `handover_refuses_a_directory_that_opens`, `reopened_store_survives_a_stop_between_id_syncs`, `next_peer_resumes_verified_progress`, `history_sync_never_reuses_earlier_leaves`, `handover_replaces_the_whole_wal`.
7. **Open** through G4. X's synced entry is never executed or re-applied; G5 delivers the blocks above X.
   - Proved by: `handover_opens_at_x`, `synced_entry_never_reapplied`, `synced_entry_above_boundary_is_corrupt`, `wal_entry_kinds_decode_strictly`.
8. **Memory:** the archive and history work's requested heap stays below 64 MiB + 96 bytes per block of the larger of this and an earlier attempt's span, QMDB's memory for the state excluded. `begin` refuses a span X.height − b + 1 over `SPAN_MAX` = 2²² before any write.
   - Proved by: `handover_memory_is_bounded`, `handover_refuses_a_span_over_the_cap`.

Y6. **Serving a sync** (S4 PR 4d). A reply that needs the tip's finalization, here or as P1's and P4's anchor, answers `busy` while marshal holds none for the published tip. (For proofs, proved by unit tests `busy_without_finalization` and `engine_serves_clients`.) A member serves Y1's state operations, Y2's pins and Y3's retained headers and receipts from its committed stores, read under the store's shared lock (`Shared`, P1). Requests and replies are Commonware resolver messages on the sync channel (network C3). A state reply holds at most `FETCH_BATCH` operations, the most whose bound fits one sync frame.
1. `Store::sync_offer` gives the published tip's header and the offer at it, read together: r, o, w and [s, e), from the state's sync boundary to its operation count.
   - Proved by: `served_offer_syncs_while_the_member_commits`.
2. A store is a CW sync `Source` over its committed database. A request is served only if its size is the state's size after a retained committed block (the state sizes record, at or above the archive's durable floor), and its start is below that size and at or above the oldest operation the log keeps (`Store::holds_request`; owner, 2026-12-15). Otherwise it gets no reply, and the syncing node tries another peer (Y1). The check and the serve are read under one lock that a prune cannot take between them, and after the check any error serving the request stops the node.
   - Proved by: `served_offer_syncs_while_the_member_commits`, `pruned_offer_syncs_while_the_member_commits` (s > 0), `served_request_refused_after_state_prune`, `state_requests_held_at_committed_sizes`, `prune_waits_for_a_checked_serve`, T13.
3. A reply holds at most `FETCH_BATCH` (129) operations, each operations request being cut to it, or one operation and the pins at s (at most 64), so one read under the lock is bounded whatever a peer asks.
   - Proved by: `served_batches_are_capped`.
4. Pins are `History::pins(b)`; backfill responses are retained blocks from the archive's durable floor through the tip, newest first, cut to fit the frame; a block missing between them is corruption.
   - Proved by: `blocks_reply_cut_to_fit`, `engine_serves_sync`, `backfill_stops_at_the_durable_floor`, `missing_retained_block_is_corrupt`, T13.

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
| A store not at the boundary record's height h or h − 1 at restart, or a root that differs from the record's | Corrupt: the node halts (G4) |
| A crash between the MMR sync and the QMDB commit | G4 recovers both stores to the boundary and replays; the restart succeeds |
| A proof built from present, consistent inputs fails its own check, or its reply is over B1's bound | Nothing sent; the proof service is disabled with a loud alarm, later requests are answered `busy`, and the node keeps validating (P5) |
| A corruption error reported by CW (checksum, malformed complete frame, missing node, corrupted data, no retained commit) | Mapped to `Error::Corrupt` with its context; the node halts. CW repairs some checksum failures by truncation instead of reporting them (signer spec J4, open finding F1). So after any stop, G4 verifies the committed boundary before the node serves again |
| A panic in a CW invariant check (Q7) | The process exits (P6) |
| Storage configuration ID missing or different | The node refuses to start (Q1) |
| A synced root, witness, range, pin or backfilled item fails its check; a peer fails or times out past its retries | Discarded; the peer is dropped and another tried within the limits; after the limits, the sync fails and is reported. Never corruption (Y1–Y3) |
| A WAL entry, read by G4 once the configuration ID exists, of another kind, a synced boundary entry with changes or above the boundary, or one at the boundary with the state not at its root | Corrupt: the node halts; a synced entry is never executed or re-applied (G4, Y5). An unfinished handover's WAL, in a directory without the ID, is removed unread (Y5 step 4) |
| A stop part-way through the handover | No configuration ID: the directory refuses to open, and the handover is redone (Y5) |
| A local storage error during a sync, including a failure to discard a mismatched database | The sync stops with it as a state error; no peer is dropped for it (Y1.4, Y1.5) |
| Oversized frames, or frames over the aggregate rate or backlog | Dropped undecoded (P2) |
| Invalid, expired or excess proof requests | `invalid`, `expired` or `busy`, before any storage lookup (P2, P3); except a receipt index past the block's receipts (`invalid`) and a block pruned after admission (`expired`), answered from inside the job (P4) |
| A proof request for pruned or out-of-range history, found when building (CW `ElementPruned`, `RangeOutOfBounds`) | `expired` ("not available"); never corruption (P4) |
| A peer returning short batches to grow the sync buffer | Held by the fetch window; buffered operations stay within the caps (Y1) |
| A stale batch after a sibling is finalized | Dropped (Q3) |
| A crash anywhere in G1–G3 or G5 | G4 on restart; marshal delivers unacknowledged blocks again (G5) |
| A history MMR with a complete leaf past the boundary, or a WAL entry above h + 1 | Corrupt: the node halts (G4) |
| A retained-block entry above the boundary, one at it that differs from the WAL's or is under another digest, a hole between the archive's floor and the boundary, or a missing or too-high floor record | Corrupt: the node halts (G4) |
| A data directory created before the retained-block archive | Another configuration ID: the node refuses to start; recreate the directory (Q1) |
| The retained-block entry at the boundary missing after a stop | Rewritten from the WAL; the restart succeeds (G4) |
| A finalization that conflicts with the committed chain or names a stale block | Corrupt: the node halts (G4, G5) |

## Security argument

Assumptions: SHA-256 is collision resistant; CW's QMDB, MMR and BMT verifiers are sound as pinned; finalized blocks are agreed (consensus spec); CW's checksums detect corruption except as F1 states.

- **One root per state.** Every root-relevant parameter and codec is fixed and checked at open (Q1), and each block is one batch (Q2). QMDB stages by key order, so staging order cannot change the root (wallet-trust S3). Honest nodes therefore compute identical roots.
- **Finalize only what is durable.** Certification waits for full execution and validation, and the finalize vote also waits for marshal's durable copy of the block (G1). Finalized blocks are applied one at a time in parent order, behind one boundary record written before either store moves (G2). They are published only after both stores commit (G3). A restart recovers both stores to the record before replaying and serving (G4).
- **Proofs only from the published tip.** Each proof is checked against the header it is sent with (P1, P5).
- **Network input is bounded.** Request frames are capped and admitted at an aggregate rate before decoding, and storage is touched only inside a bounded job (P2–P4). Sync holds requests outside a fixed window, so fetched-but-unapplied data is capped (Y1).
- **History survives pruning.** Pinned nodes keep the root and the retained proofs (M3). Kind-1 proofs are built at the anchor's size (M4), and in-flight jobs keep their inputs (P4).
- **Sync trusts only X.** The ops root is tied to X's state root through the witness, the range is proved safe, and the rebuilt canonical root is checked again (Y1). History, headers and receipts all hang from X by hashes (Y2, Y3).
- **A handover is all or nothing.** The configuration ID is written only once every store holds X (Y5), so a stop part-way never opens. The synced boundary entry is marked as such and never executed or re-applied, so no state change is ever taken on trust (G4).

## Test plan

S4 runs wallet-trust T1–T12 and adds the tests below, in `crates/execution` (state, history, gates), `crates/wallet` (verifiers, vectors and the signed 20-member fixtures) and `sim/` (scenarios). The node's serving and sync paths are built in `sim/` against CW's deterministic runtime, until `kestrel-node` exists. Live consensus in `sim/` runs at 7 and 19 validators.

| Rules | Tests |
| --- | --- |
| Q1 | `qmdb_config_pinned`, `config_id_mismatch_refuses_open`, `interrupted_create_never_opens`, `create_refuses_existing_storage`, `value_bound_on_write`, `value_bound_on_read`, `vectors/state-genesis-root.json` |
| Q2 | wallet-trust T9 (a)–(e), T9 (f) (two translators, sequential and parallel) |
| Q3–Q4 | `speculative_root_equals_applied_root`, `stale_sibling_batch_dropped`, `applied_root_matches_header`, `root_mismatch_halts` |
| Q5 | wallet-trust `state-proof-*` vectors, including one key alone (cyclic span) |
| Q7, P6 | `proof_task_panic_exits_process` |
| Q8 | `state_log_bounded_across_periods`; M-4 |
| G1–G5 | `certify_waits_for_execution`, `certify_rejects_and_writes_nothing`, `certify_writes_nothing_durable`, `evicted_state_executed_again`, `certified_path_kept_side_branches_capped`, `certify_refuses_foreign_branch`, `another_body_under_a_held_header_refused`, `rebuild_depth_recorded`, `rebuild_depth_counts_executed_ancestors`, `wal_entries_round_trip_at_codec_limits`, `oversized_blocks_refused`, `apply_in_parent_order`, `never_apply_descendant_batch`, `readers_stay_on_published_view`, `tip_published_after_commit`, `wal_keeps_only_what_restart_needs`, `wrong_applied_history_root_halts`, `crash_between_wal_qmdb_mmr_publish`, `crash_between_store_syncs_restarts`, `torn_writes_inside_syncs_restart`, `restart_halts_on_stores_off_the_boundary`, `restart_halts_on_history_ahead_of_boundary`, `restart_removes_an_uncommitted_entry`, `restart_halts_on_wal_entry_past_h_plus_one`, `interrupted_removal_reopens`, `restart_takes_nothing_from_consensus`, `restart_before_pruning_resumes_it`, `malformed_wal_frame_is_corrupt`, `boundary_record_with_both_copies_damaged_halts`, `restart_reads_up_to_the_replay_bound`, `restart_halts_on_two_entries_at_one_height`, `restart_halts_on_malformed_wal_parent`, `restart_checks_wal_receipts_before_the_archive`, `delivery_refuses_a_gap_before_its_body`, the corruption classifier's variant tests, `restart_rewrites_missing_archive_entry`, `restart_halts_on_archive_ahead_of_boundary`, `restart_halts_on_wrong_archive_entry`, `restart_halts_on_archive_hole`, `pre_archive_directory_refused`, `deliver_commits_in_height_order_and_is_idempotent`, `deliver_duplicates_in_ack_window`, `deliver_after_crash_before_ack`, `delivered_payload_checked_against_its_roots`, `redelivery_after_prune_keeps_the_window`, `redelivery_across_the_ack_window` (a crash after three commits before marshal syncs its acknowledgements, near genesis too, and repaired blocks with no certificate at their height); sim `s4_offline_member_catches_up`; T6's kill-at-release run with real S4 execution |
| M1–M4 | `vectors/history-root.json`, `history_checked_before_append`, `history_count_and_root_after_append`, `history_speculative_equals_applied`, `history_prune_keeps_root_and_proofs`, `history_proof_at_anchor_size`, `history_proof_unavailable_outside_window` |
| R1–R3 | `vectors/receipts-root.json`, wallet-trust `receipt-proof-*`, `archive_holds_every_committed_block`, `archive_pruned_at_retention_boundary`, `archive_pruned_at_a_section_start_tip` |
| P1–P5 | `state_proof_matches_served_header` (with concurrent application), `oversized_frame_dropped_undecoded`, `aggregate_rate_limits_all_peers`, `invalid_request_rejected_before_queue`, `expired_request_rejected_before_queue`, `no_lookup_before_admission`, `proof_queue_full_answers_busy`, `proof_job_deadline`, `response_size_bounded`, `prune_during_proof_job`, `self_check_failure_disables_proof_service` |
| Y1–Y6 | `sync_rejects_root_not_in_header`, `sync_rejects_bad_witness`, `sync_rejects_last_commit`, `sync_rejects_unaligned_start`, `sync_fetch_window_bounded`, `sync_rejects_rebuilt_root_mismatch`, `faulty_peers_dropped_and_next_tried`, `peer_dropped_after_its_retries`, `sync_fails_after_peer_limit`, `sync_resumes_after_interruption`, `synced_state_matches_reference`, `history_sync_genesis_empty`, `history_sync_appends_retained_suffix`, `history_sync_rejects_bad_pins`, `history_sync_never_reuses_earlier_leaves`, `history_sync_after_interrupted_sync`, `history_sync_after_boundary_ahead_of_journal`, `history_sync_refuses_bad_bounds`, `history_sync_takes_exactly_the_suffix`, `history_sync_short_suffix_stays_short`, `history_sync_in_chunks_takes_exactly_the_suffix`, `history_sync_long_slice_is_applied_whole`, `history_sync_local_error_is_not_the_peers`, `backfill_accepts_chain_down_to_floor`, `backfill_rejects_broken_parent_chain`, `backfill_rejects_wrong_height`, `backfill_rejects_receipts_root_mismatch`, `young_chain_sync_does_not_need_pruned_data`, `handover_opens_at_x`, `handover_crash_at_each_step`, `handover_restarts_with_another_x`, `handover_refuses_a_directory_that_opens`, `handover_refuses_steps_out_of_order`, `handover_drops_bad_peers_and_goes_on`, `handover_torn_writes_restart`, `handover_replaces_the_whole_wal`, `handover_refuses_a_span_over_the_cap`, `handover_memory_is_bounded`, `synced_entry_never_reapplied`, `synced_entry_above_boundary_is_corrupt`, `wal_entry_kinds_decode_strictly`, `served_offer_syncs_while_the_member_commits`, `pruned_offer_syncs_while_the_member_commits`, `served_batches_are_capped`, `sync_keys_round_trip`, `largest_sync_reply_fits_the_channel`, `offer_needs_the_tips_finalization`, `blocks_reply_cut_to_fit`, `no_store_no_reply`, `engine_serves_sync`, T13 |

**T13 Sync from empty storage** (`sim/` `s4_sync_from_empty`, 7 validators). An empty node hands over (Y5) to a live member's tip X, with b from a 24-height window, from members serving Y6; no block below b is ever asked for.
1. Killed mid-state-sync and mid-backfill, it resumes. After the first kill the state sync, whose journal lies within the undurable tail Y1.5 lets CW lose, fetches the range at most once more (reuse across durable sections is `sync_resumes_after_interruption`'s). After the second, the completed state is reused, fetching only its last commit, and the backfill reuses its held run.
2. Peers with a wrong r, a bad witness, an unaligned start, a last-commit proof for another operation, wrong pins or a broken header chain are each refused, for that reason. It completes from an honest peer cutting its batches to seven operations; Y1.3's window, which bounds what such a peer makes the node buffer, is proved by `sync_fetch_window_bounded`.
3. The store opens at X and serves a kind-1 proof of its oldest retained receipt, and a tip state proof, that the wallet verifies.

Pass bar: the store's tip, state root, history root and leaf count are X's at the serving member, and its blocks are every member's b … X, nothing below b, so no refused peer's data were installed.

**Measurements S4 reports** (decision 0030). Ignored tests in `sim/src/measure/`, run by hand on the benchmark machine, never in CI or the nightly run. Their results replace wallet-trust's estimates in its Sizes table and fix the Limits table. Keys stored apart: each account holds a balance leaf and a key record; in the leaf: one record of both.
1. State proof sizes, present and absent, at 10⁴ and 10⁶ accounts in both shapes; the wallet verifies every proof. 10⁷ is not measured: no pass bar needs it (owner, 2026-12-12).
   - Proved by: `measure_state_proof_sizes`.
2. T1's bytes at 7, 19 and 20 members, summed in-process from signed fixtures, for a balance and for an absence, each under 1 MB at 20. Live T1, with epoch changes, handoff verification and byte counts at the wallet's socket, is M3's (owner, 2026-12-12).
   - Proved by: `measure_t1_fixture_bytes`.
3. The kind-1 receipt proof of the oldest block of RT1's 7 days at 250 ms, which the wallet verifies.
   - Proved by: `measure_kind1_receipt_proof`.
4. At 10⁶ accounts, keys stored apart, with the state's files in RAM on tmpfs (owner, 2026-12-12). Drive runs are reported only as observations on one consumer SSD, which degrades under sustained writes, and are not a pass bar. The measurements are: resident memory at a restart, while proving, and while staging and applying a near-cap batch (G1's largest change and receipt counts, with as many new key records as fit the entry cap) (owner, 2026-12-12); QMDB's disk use; warm proof build time; the state log's growth per balance update; and the open time of one committed state as built and after pruning (F5).
   - Proved by: `measure_state_at_a_million_accounts`.
5. The Limits table's final values.

## Open questions

- **O-S4 (closed by M1 PR 2c2, decision 0036):** the WAL entry is the execution spec's (WAL entry), with the protocol crate's bounds. S4's provisional form had no finalization and bounds derived from the design.

Resolved by the owner on 2026-12-10 (decision 0024):
- **O-S1:** the two `exclusion_proof` panics are invariant checks, reachable only through a CW writer bug or tampering that passes the checksums. They are accepted with no patch and no upstream issue, and a proof-task panic must exit the process (Q7, P6).
- **O-S2:** variable-size QMDB for two record shapes under one root.
- **O-S3:** both wallet-trust corrections approved.

## Changelog

- 2026-12-12 (F5; owner decision 2026-12-12): Q8, the store prunes its state to QMDB's inactivity floor once per period, first in `prune_retained`. Y6 refuses a request a prune passed (decision 0031).
- 2026-12-12 (S4 PR 5; owner decisions 2026-12-12): the measurements S4 reports are tests in `sim/src/measure/`. T1's bytes come from signed fixtures at 7, 19 and 20 members, and live T1 moves to M3. QMDB's resident memory at 10⁶ accounts joins them, and 10⁷ accounts leaves them (decision 0030). The state log's growth and open time are measured for F5.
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
- 2026-12-10: revised after Codex round 2, which rejected on two Highs (findings file, Round 2):
  - Y1 adds a fetch window and byte cap, so fetched-but-unapplied operations are bounded;
  - P2 caps request frames and adds an aggregate rate and backlog before decoding, with storage lookups only inside jobs; wallet-trust B1 gains the frame limit;
  - follow-ups fixed now: one storage boundary record, written before either store moves, with the expected post-append root; G4 recovers both stores to it before WAL replay; readers stay on the published view through G2;
  - Y1 verifies the last commit with `ProofExt` and its leaf count, and requires s ≤ floor < e;
  - Y2 handles genesis and initializes with b..X.height; Y3 backfills RT3's recent finalizations; Y4 never needs pruned data;
  - `inactive_peaks = 0` is scoped to history, and M3's citation is corrected;
  - Q7 adds the spawning rule (Commonware's runtime only, never `tokio::spawn`), also in `CLAUDE.md`.
- 2026-12-11: Q1: the configuration ID is written after genesis commits, and creation refuses a database that is not fresh (`NotFresh`), so an interrupted creation never opens (owner, PR #27). The ID encodes the genesis row as its procedure, not the genesis set; the chain ID binds the set (owner).
- 2026-12-11: S4 PR 2 (history, receipts, G1–G4): G2 step 4 drops WAL entries below h − 1 after publishing; tests added for certification refusals, restart on stores off the boundary, WAL retention and creation over existing storage; open question O-S4 records the provisional WAL entry and block bounds.
- 2026-12-11: S4 PR 2 after Codex's review (`prompts/reviews/s4-pr2-history-commit-codex-findings.md`): G4 opens the MMR whole and halts on a complete leaf past the boundary instead of truncating it; QMDB's bounded reopen is noted and unneeded; restart resumes WAL pruning, replays one block at a time, halts on a missing WAL parent, and sorts consensus's finalizations (conflicting or stale ones halt, unheld ones are returned). New G5: catch-up by delivered finalized blocks, idempotent across a crash before acknowledgement. G1 refuses oversized blocks and caps speculative blocks and bytes; the Limits table gains the provisional block, speculative and replay bounds (O-S4, owner). CW corruption errors map to `Corrupt`.
- 2026-12-11: S4 PR 3a (after the owner's PR 2 round-2 notes): P4 checks a kind-1 request against the history MMR's retained window before building, and answers CW's `ElementPruned` and `RangeOutOfBounds` `expired` ("not available"), never corruption. Tests added for the corruption classifier per variant, a boundary record with both copies damaged, and the replay bound exactly. The wallet's `state-proof-*` and `receipt-proof-*` vectors exist (`crates/wallet/vectors/`).
- 2026-12-11: S4 PR 3b (owner's decision): the retained-block archive (R3), a CW prunable archive keyed by height and digest holding each committed block's header and receipts. G2 gains step 4, the archive write (synced) after the QMDB commit and before publication (publication and WAL pruning become step 5; WAL pruning is unchanged). G4 gains step 3: an archive entry above the boundary, or one at it that differs from the WAL's, is corruption, and a missing one at the boundary is rewritten from the WAL. The archive is pruned at the retention boundary.
- 2026-12-11: S4 PR 3b, Codex round 1 (owner): the archive's floor is a durable record, raised before pruning, and restart requires every height from the floor through h (no holes); an existing entry at h must also be under the record's digest; the configuration ID encodes the archive's layout, so a directory created before the archive refuses to open and is recreated (no backfill); G4 states the full commit order; R3's rounding is from the clamped boundary min(b, tip).
- 2026-12-11: S4 PR 3c (store-side proof inputs): P4 pins inputs by copying them out of the store when a job starts (the job owns them), instead of the store skipping data a job holds; P1's one step is a read of the single-owner store; pruning the archive also prunes the history MMR below the same m (M3, R3).
- 2026-12-11: S4 PR 3c, Codex round 1 (owner): retention pruning runs at most once per archive section, both stores at the section start, which bounds CW's persisted-pin growth (one entry per prune; open upstream item); interrupted prunes in either order reopen; G2 describes exclusive store ownership as P1 does; kind 0 uses the block's own header as the anchor.
- 2026-12-11 (owner): retention pruning moves only to a multiple of the pruning period P: the epoch length L from M3, so pruning runs at the epoch boundary, and a fixed 2¹⁸ heights in M2's single epoch. This caps CW's leftover history pins at about one per day (F3) without patching CW, at the cost of keeping blocks up to one period beyond b.
- 2026-12-11: S4 PR 3d: the node's proof service over typed requests (the request and reply frames come with their own spec): the store shared behind an async read-write lock, the deadline checked when a builder takes a job, and a response over B1's bound treated as corruption (P3, P5).
- 2026-12-11 (owner): a failed self-check or an over-bound reply disables the node's proof service (a loud alarm; later requests answered `busy`) instead of stopping the node, so a deterministic proof-building bug cannot stop every validator at once. Store corruption still stops the node through the store's own checks (P5).
- 2026-12-12 (owner, Codex round 1 on PR 3d): the disabled flag is re-checked immediately before a reply is sent; a store error stops admission and both builders before `run` returns; a clock that went backwards counts a job as late; P5 states that the failing job gets no reply.
- 2026-12-11: P2 step 3 decodes the request frame wallet-trust now specifies (draft, decision 0026).
- 2026-12-12 (owner): P2 states exactly which frames are dropped unanswered and which are answered `invalid`. The failure table names the two answers given from inside a job. Limits gains the reply cap.
- 2026-12-12 (S4 PR 4a; approved by the owner on 2026-12-12, peers keeping their own starts):
  - Y1.3 measures the window's prefix from the engine's lowest operations request, so a resumed sync, which already holds operations past s, is not held forever;
  - Y1.4 records the configuration ID only after the install;
  - new Y1.5 states the peer rules: retries, dropping, keeping verified operations, never corruption.
  - After Codex round 1:
    - Y1.3 holds the prefix at s while the boundary request is outstanding, and refuses a response of the wrong kind, or one longer than asked, before counting it;
    - Y1.5 says when verified operations are reused, and that a local storage error stops the sync;
    - the bytes-per-response limit names CW's bound, and the Limits table says where the sync limits live.
  - After Codex round 2:
    - Y1.3 says when CW asks for the boundary, and that only a fresh sync applies nothing before it;
    - Y1.4 and Y1.5 say that only the journal's contiguous run is reused, and that a failed discard stops the sync.
- 2026-12-12 (S4 PR 4b):
  - Y2.3 says which pin errors drop the peer and that held leaves are reused;
  - Y3 bounds a response at 1 to 256 blocks, all or nothing, and refuses too many receipts and blocks below b;
  - owner approval pending: the finalizations' backfill moves to M1's node wiring, with marshal.
  - After Codex round 1: Y2.3 rebuilds the MMR from the pins every time, since a reused peak could hide a wrong pin, and checks the pin count before touching storage, so CW's errors are local; Y3 also checks each header's height.
  - After Codex round 2: Y2.1 goes through `init_sync`'s reset instead of `init`; Y2.3 checks the node's b, height and digest count before CW; Y3 names X as the first header.
  - After Codex round 3: Y2.1 and Y2.3 describe the rebuild and the streamed digest count exactly.
- 2026-12-12 (S4 PR 4c; owner decisions 2026-12-12, decision 0027):
  - new Y5, the handover from synced stores to a normal store (option A): state, archive and history are filled, then X's synced boundary entry, the boundary record, and the configuration ID last; the store then opens through G4;
  - Y1.4 no longer records the configuration ID; Y5 does;
  - the WAL entry gains a kind byte (O-S4): 0 for a certified block, 1 for a synced boundary entry with no changes; G4 never executes or re-applies a synced entry, and the configuration ID covers the entry's layout;
  - Y3: the finalizations' backfill moves to M1, from marshal's finalization store (approved).
  - After Codex round 1: Y5 checks the pins before reading the archive, streams the digests in bounded chunks, and always replaces the WAL.
  - After Codex round 2: the handover syncs the state itself, so no state from another directory can reach it; the WAL is removed unread; b is R3's, so the handover holds no more than R3 keeps.
  - After Codex round 3: step 5 records the root Y1 verified, with no second check; the WAL failure row covers G4's reads, and an unfinished handover's WAL is removed unread.
  - The owner's memory bound (2026-12-12): step 8 and `SPAN_MAX`. CW's archive index and per-file costs are the only parts that grow with the span, so the span is capped and the bound stated and measured. After Codex round 4, the bound budgets the key table's doubling, a full response, per-file costs and a retry's earlier span. After round 5, it explicitly excludes all of QMDB's memory for the state, and the test makes the doubling coincide with a full response. After round 6, the 448 MiB is labelled as the archive and history budget, and QMDB's rebuild scratch space is named in the exclusion.
- 2026-12-12 (S4 PR 4d): Y6, serving a sync from a live member's committed stores; T13 restated as short rules for its `sim/` run.
- 2026-12-12 (S4 PR 4c3; owner decisions 2026-12-12):
  - Y5 step 0: the handover's staging marker, the configuration ID under key 1 of the configuration partition, written before anything else. A stale marker removes every partition a handover writes, unread. The operator no longer wipes an unfinished handover before upgrading. The storage format version becomes 2.
  - After Codex round 1: every write to the configuration partition lands in both CW copies, so one damaged copy cannot turn a handed-over store into a stale-marker cleanup; data without a marker are refused, not removed; the stale marker's partition is removed last; creation and `State::sync` refuse another binary's marker before opening a store.
  - After Codex round 2: a read of the configuration partition that finds a key rewrites both copies before acting on it, so a copy left behind by a stop between two syncs is repaired first (Q1); Y5 states that removals are durable one by one, that every store is durable before the ID, and what a same-format redo reuses; Y1.5 restores what a retry loses.
  - After Codex round 3: Q1 scopes the creation guarantee to a stop before the ID is durable and names `ConfigIdExists`; `State::sync` is the handover's alone; Y1 ties each rule to its test; Y5 step 0 orders the marker before the data stores' writes, and step 6 qualifies the redo's reuse.
  - The history journal's blob and the state log's section grow from 4,096 to 65,536 items, so the history needs about 140 files under the cap (F4).
- 2026-12-12 (S4 PR 4c2; owner decisions 2026-12-12):
  - R3: storage raises the retention rule's b so a node keeps at most `SPAN_MAX` heights, and reports it for the node's alarm. A syncing node takes b from the same rule at X, so any honest node at X holds what it needs.
  - The archive's section grows from 1,024 to 65,536 heights, so the archive needs at most 136 files under the cap (F4).
  - The configuration ID encodes what places data on disk: the archive's section, the history journal's blob, the state log's section, each paged journal's page size and the compression. So a directory written with other values refuses to open, and is recreated (pre-launch).
  - After Codex round 1: the page sizes and compression join the ID; the honest-node guarantee needs a non-decreasing b; the file count holds once each period's prune has run.
  - After Codex round 6: the operator wipes an unfinished handover before a binary with another ID retries it; Y4's young chain is exactly R3's b at X = 0; the pin estimate is at the 250 ms target.
  - After Codex round 5: Y4's young chain is the case where R3's b at X is 0, so its span is within `SPAN_MAX`; a handover interrupted under another storage format is wiped by the operator (a staging format marker is an owner question, STATUS).
  - After Codex round 4: an explicit storage format version covers what no derived field does; the pin growth is per newly pinned peak; the extra retention from M3 includes a section.
  - After Codex round 3: the ID also encodes the header's version, the receipt's width, the WAL entry's bytes, the WAL blocks G4 reads at restart and the boundary record's layout; G4 refuses a floor above h − 1; the M3 height and pin bounds are left to L.
  - After Codex round 2: retention keeps the tip's parent, so a syncing node's range is never empty after a long halt, and `begin` refuses b ≥ X.height (X above genesis); the window's widening and how a syncing node learns b move to the node (STATUS); the ID gains the codecs' decode bounds and whether compression is on, from one constant; the section count is M2's.
- 2026-12-12 (owner, decision 0034; Codex round 5 on PR #50 added the acknowledgement window, ancestor rebuilding and checked tail removal): unfinalized blocks live in marshal's cache, as Commonware and alto do. G1 writes nothing durable and keeps executed states in a 32-entry memory cache that never refuses certification. G2 step 1 writes h's WAL entry before the boundary record. G4 replays no speculative blocks. The WAL's contents change the configuration ID (M1 PR 2).
- 2026-12-12 (owner's process rules): G5 no longer waits for the voter, B3's harness checks at certification, and Y5's kind-1 finalization feeds execution AP6.
- 2026-12-13 (M1 PR 2c1, decision 0034 built): G1 writes nothing and caches executed states; G2 step 1 writes the WAL entry; G4 replays no speculative block and removes a checked h + 1 entry; G5's acknowledgement window. Proof lines name `executed_states_capped`, `certify_refuses_foreign_branch` and `deliver_duplicates_in_ack_window`, and `apply_in_parent_order` describes a gap. No rule changed.
- 2026-12-13 (M1 PR 2c1 after Codex round 1, `prompts/reviews/m1-pr2c1-codex-findings.md`; owner on R3): R3 keeps G5's acknowledgement window, lowering b to at most tip − `max_pending_acks`. G1's cache evicts only blocks no cached block builds on. G5 step 3 uses a cached state only for the same block's payload. G4 counts WAL entries over the whole log and halts on two at one height.
- 2026-12-13 (M1 PR 2c1 after Codex round 2; owner's decision (A)): G1 checks a block's body against its header's `tx_root` before any lookup, and the digest is then its only identity; G5 step 3's same-payload condition is removed. Each WAL header read at restart must decode at its section's height; the Limits row states restart's actual read bound. Y2's b is at most X.height − `max_pending_acks`.
- 2026-12-13 (M1 PR 2c1 after Codex round 3; owner's option (a)): restart checks h's WAL receipts against its header before any store moves; value lengths are bounded before a block is sized; delivery refuses a gap from the header before checking the body. Open for 2d: the test path's stand-in body hash bypasses a synthetic genesis, and a protocol genesis redelivered halts (STATUS).
- 2026-12-13 (decision 0034's addendum, owner): G1 records the ancestors each rebuild executed. The Limits row states how rebuild memory grows; memory under a long stall of finalization is open finding F6 (no certification cap, owner).
- 2026-12-13 (M1 PR 2c2; owner): O-S4 closed by the execution spec's WAL entry (decision 0036); G2 step 1 and Y5 step 4 point to it. The block bounds come from the protocol crate.
- 2026-12-13 (F6's O2, owner; decision 0037): G1's cache keeps the path to the newest block a certification executed whole, and others only while at most 32 are held in all, so a block on that path executes alone. The Limits row gives the measured memory.
- 2026-12-13 (M1 PR 2d1): G1 binds a real block by its chain ID and BV1's `tx_root` and `context_digest`, reads ancestry for headers alone and refuses a parent of another chain; the stand-in body hash is removed.
- 2026-12-13 (V2's retention floor; owner): R3 keeps V2's 12,000 heights below the tip, which hold G5's acknowledgement window, instead of that window alone; Y2 refuses a handover's b above X.height − 12,000. A smaller window exists only in unit tests and under `test-utils` (`Kept::for_tests`). The storage format version is 3, so a directory pruned under the older window is refused at open and recreated (`pre_archive_directory_refused`).
- 2026-12-15 (M1 PR 7a; decision 0052): P2's backlog is CW's channel queue for the proof channel; P5's self-check also requires the bundle's finalization to name its anchor (`bundle_finalization_names_the_anchor`), and Y6's `busy` is proved by `busy_without_finalization`.
- 2026-12-15 (M1 PR 8a; owner, decision 0053): Y6's requests and replies are Commonware resolver messages on the sync channel; `FETCH_BATCH` is 129, the most whose CW bound fits one sync frame; Y3 fetches no finalizations below X in M1; the Limits table gains the serving bound.
- 2026-12-15 (M1 PR 8a; owner, after Codex round 2): Y6.2 serves a state request only at a size in the new state sizes record (G2 step 4, G4 step 3, Y5 step 3), from a start the log keeps; after that check any serving error stops the node. The storage format version is 4.
