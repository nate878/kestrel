# kestrel-execution

Owns the ledger, staking, fees and the canonical state root over Commonware QMDB.

**Specs:** `docs/spec/storage.md` (Q1–Q6, state scheme 1; M1–M4 history; R1–R3 receipts and retained blocks; G1–G5 certification, commit, publication, restart and catch-up; Y1 state sync); `docs/spec/wallet-trust.md` (S1–S3); `docs/spec/execution.md` (A1 and the genesis state so far; M1 PR 2 plan `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md`); `docs/spec/protocol.md` (Genesis, P5's W1 item); `docs/spec/consensus.md` (W1).

Depends on `kestrel-consensus` for W1 admission and, from M1 PR 2d, the context and the pinned elector (plan D-4).

## Public interface

The HeaderV1 reader, the receipt leaf and state scheme 1 are `kestrel-protocol`'s (protocol P6); the store reads headers with it.


`ledger::records` (execution A1):
- `BalanceLeaf { balance, nonce, has_keys }` (32 bytes) and `KeyRecord { public_key, recovery }` (1,379 bytes), each with `encode` and an exact `decode`; `leaf_key(account)` is `H("KESTREL-BALANCE", account hash)` and `key_record_key(account)` is `H("KESTREL-KEYS", account hash)`, both from `Record` (A2).
- `records::account(address, leaf, keys)` reads an account's two stored values. A `RecordError` is corruption: a malformed record, a flag that disagrees with the key record's presence, or keys that do not hash to the account.

`ledger::execute` (execution V1, V3–V6, E1–E5, F1; V2 and block validity follow in 2d):
- `execute(&View { state, parent }, &Params, height, txs, payout)` runs a block's transactions in order on a `BTreeMap` overlay of its parent's state: the parent's staged batch read through to the applied state, or the applied state itself. Each check sees the state the transactions before it left. It returns `Ok(Ok(Executed { changes, receipts }))`, `Ok(Err(Invalid { index, reason }))` for an invalid block (`index` = the transaction count for the tips' credit to the payout), or `Err` for a storage fault or corrupt records (A1), which stops the node.
- `changes` holds the final value of each touched key once (E5). `receipts` has one receipt per transaction and, when a tip was paid, the tip receipt last (E4).
- `Params::of(genesis)` takes the chain ID and fees from the genesis. `cost(params, tx, creates_recipient)` is F1, with checked arithmetic.

`genesis` (execution, Genesis state; protocol, Genesis and P5):
- `admit(genesis)` admits its committee for consensus (W1), refusing a member suite other than `0x0001` or a key that does not decode.
- `changes(genesis)` is the genesis state: each account's leaf with nonce 0 and its key record where given, and a zero leaf for a payout absent from the accounts.
- `header(genesis, state_root, history_root)` is the genesis header: height 0, the genesis time, zero parent and `context_digest`, empty transaction and receipt roots, and `next_committee` the record's hash.

`state` (storage spec Q1–Q6):
- `State::create` applies the genesis set as one batch in a fresh data directory, then records the storage configuration ID last; it refuses a directory with an ID (`ConfigIdExists`) or a handover's staging marker (`NotFresh`). `State::open` refuses a missing or different ID before Commonware opens any database. Every write to the configuration partition is synced twice, and every read that finds a key syncs twice before acting on it, so both Commonware copies hold the same keys (Q1).
- `State::get_at(parent, key)` reads `key` in a staged batch, through its chain to the applied state (CW's `MerkleizedBatch::get`), or in the applied state.
- `State::stage(parent, changes)` merkleizes one block's `Changes` (each key once, final value or delete) on its parent's batch, or on the applied state. Values outside 1..=4,096 bytes are refused.
- `State::apply(batch)` applies and durably commits one finalized batch; a stale sibling's batch is refused and changes nothing.
- `State::root` (whose `kestrel_protocol::state::scheme1` is the header's `state_root`), `prove_present`, `prove_absent` (both Commonware forms), `prune`.
- `State::sync(context, layout, state_root, peers)` is Y1, crate-internal: only `Handover::sync_state` calls it, after `begin` has checked and written the staging marker. It takes each `Peer { offer, source }` in turn, up to `PEERS_MAX` (8):
  - **Checks:** `Offer { root, ops_root, witness, range }` is checked against the header's `state_root` (scheme 1 and the witness), along with the range's alignment (`CHUNK_OPS`) and the last commit at e − 1.
  - **Replay:** CW's Current sync replays through a window that holds requests more than `WINDOW` (8,192) operations past the contiguous prefix returned to the engine (s while the boundary request is outstanding), with a 10 s per-request timeout, `RETRIES_PER_PEER` (3) retries and a per-response bound. A response of the wrong kind, or longer than asked, is refused before it counts.
  - **Install:** the database is installed only if its canonical root is r. No configuration ID is recorded: the handover (`Handover`, Y5) records it last, so an interrupted sync resumes by calling it again (Y1.4).
  - **Result:** the state and each dropped peer's `Reject`. `SyncError::Failed` lists the reasons once every peer has been dropped. A peer's fault is never corruption. A local storage error, including a failed removal of a mismatched database, stops the sync as `SyncError::State`.
- `PINNED` and `StorageParams::id`: the root-relevant parameters and the ID derived from them.
- `record_key(kind, account)` is the state key of the account's record of a `Record` kind (`kestrel_protocol::state::Record`, A2). Every record goes under one.

`history` (storage spec M1–M4, Y2):
- `History::init(context, prefix, strategy)` opens the persisted history MMR, keeping every complete leaf (G4 checks the count).
- `History::stage(parent, block_digest)` merkleizes one leaf on a staged parent or on the applied MMR; `batch_root` gives its leaf count and root. `History::apply` applies one staged batch and syncs it.
- `History::root`, `leaves`, `oldest` (the oldest retained leaf), `prune(below)` (keeps the root and every retained proof) and `proof(leaves, height)`, built at an anchor's size (M4). A request outside the retained window, checked before anything is built, and a leaf Commonware reports pruned or out of range, give `Error::Unavailable`: answered "not available", never corruption (P4).
- `History::pins(b)` is what a peer serves for a sync from b: the pinned nodes at b, in CW's `nodes_to_pin(b)` order.
- `History::sync(context, prefix, strategy, Target { height, history_root }, b, pins, digests)` is Y2. It checks the node's own inputs first: X.height within CW's range, and b < X.height, or b = 0 at genesis. It checks the pin count against `nodes_to_pin(b)`, calls CW's `init_sync` with the peer's pins over b..X.height (0..1 at genesis, where nothing is appended), and appends exactly the X.height − b verified block digests of b … X.height − 1. Nothing an earlier attempt left is reused: an MMR `init_sync` finds holding leaves past b is destroyed and synced again. It returns the MMR only if it holds X.height leaves with root X.`history_root`; otherwise the MMR is discarded. Errors:
  - `SyncFailure::Peer(SyncReject)` drops the peer: a wrong pin count or a wrong root. It is never corruption.
  - `SyncFailure::Local` covers every CW error, since with the count right and nothing reused only the node's storage can cause one. It also covers the node's own mistakes: a b or height out of range (`Error::SyncRange`), or a digest count other than X.height − b (`Error::SyncDigests`).
- `hasher()` and `INACTIVE_PEAKS`: `Standard<Sha256>` with `ForwardFold`, `inactive_peaks = 0`.

`store` (storage spec G1–G5, R3, Q3, Q4, M2, Y3):
- `Store::create(context, layout, genesis body bytes)` decodes the body (P5's body checks and P2's bounds) and admits its committee (W1) before touching storage; either refusal is `Error::Genesis`. It then builds the genesis state and header, creates every store in an empty data directory and commits height 0 like any other block; the configuration ID is written last. `Store::create_executed(context, layout, Block)` does the same from a genesis block executed elsewhere, for S4's synthetic genesis sets (plan D-3; behind `test-utils` from 2d). `Store::open(context, layout, finalized)` recovers both stores to the boundary record, resumes WAL pruning, replays the WAL's certified blocks one at a time checking their lineage, commits those consensus reports `finalized` (height to digest), then publishes; it returns the finalized blocks the WAL does not hold, for the caller to deliver.
- `Store::certify(block)` executes the block on its parent (state batch, receipt tree, history leaf), checks every header root and syncs it to the WAL; a refusal is a `Reject` and writes nothing. A speculative block past `MAX_PENDING_BLOCKS` or `MAX_PENDING_BYTES` in the WAL above the committed height is refused (`TooManyPending`). `Store::finalize(digest)` commits finalized blocks in parent order: boundary record, history MMR, QMDB, retained-block archive, publication. `Store::deliver(block)` is catch-up (G5): it certifies and commits a finalized block delivered in height order, idempotently, never refused for the speculative bounds. `Store::propose(parent, changes, receipts)` gives the `Roots` a block on `parent` must carry, writing nothing.
- `Store::published()` is the readers' handle on the tip (`Tip`); `Store::state()` and `Store::history()` are the committed stores.
- `Store::retained(height)` reads a committed block's header bytes and receipts (`Retained`) from the retained-block archive (R3), a CW prunable archive keyed by height and digest, in sections of 2¹⁶ heights; `retained_from()` is the lowest height held. `Store::prune_retained(b)` first raises b so that b … tip is at most `SPAN_MAX` heights, and lowers it to at most the tip's parent, so a syncing node's range is never empty; it returns a `Retention { b, capped }` report for the node's alarm (R3); `retention(b, tip)` is the same cap, which a syncing node applies at X. It then prunes below s, the multiple of `PRUNE_PERIOD` at or below that b, while the archive or the history MMR still holds data below s: first the state, to QMDB's sync boundary (its inactivity floor rounded down to a bitmap chunk; Q8), then the archive (its durable floor raised to s first), then the history MMR. Right after it, the state log holds at most 3n + 1 operations past the floor for n active keys, plus less than one section (F5). The period is 2¹⁸ heights in M2's single epoch and the epoch length from M3, so pruning runs at most once per period (about a day), which caps CW's persisted MMR pins (F3); a repeated call finishes an interrupted prune. The node supplies b from its retention rule. The floor never decreases. Under the cap, once each period's prune has run, the archive spans at most 68 sections, 136 section files.
- `Backfill::new(x, b)` and `accept(blocks)` are Y3's headers and receipts. Each response holds 1 to `BACKFILL_BATCH` (256) blocks, newest first. Every block must hash to the digest the chain from X names and be one height below the block before, and its receipts must have the header's `receipts_root` and fit in a block. A response is accepted whole or refused whole (`BackfillReject`, which drops the peer). `next()` is the height wanted next, until b is accepted.
- `Handover` is Y5, the handover from a sync to a normal `Store`:
  - `Handover::begin(context, layout, x, b)` keeps the context and layout for every later step. It refuses b not below X.height (above genesis), a span X.height − b + 1 over `SPAN_MAX` (2²² blocks) and a directory that holds a configuration ID. It then reads the staging marker, the configuration ID an unfinished handover was written under (key 1 beside the ID): another binary's removes every partition a handover writes, whole and unread, the marker's last; no marker with data present is `NotFresh`, and nothing is removed. Unless it was this binary's, the marker is then written before any other write (Y5 step 0). It reuses the archive's held run only if that run is this X's and b's, and otherwise destroys the archive and writes the floor b.
  - `sync_state(peers)` runs Y1 to X's `state_root` with the handover's own context and layout; a failed sync is retried with other peers, and a state synced earlier is closed first. A state is never passed in, so the ID can only stamp a directory whose state was synced there.
  - `next()` and `backfill(blocks)` run Y3 into the archive, syncing each response. A refused response (`Backfilled::Refused`) writes nothing and hands the `Handover` back.
  - `finish(pins)`, once the state is synced and the backfill complete (otherwise `Error::Handover`, before any write):
    1. builds the history from the pins (counted before the archive is read) and the archive's digests, streamed in chunks of at most 4,096 and appended in MMR batches of at most 4,096, then appends X's leaf;
    2. removes the WAL partition unread, so nothing an earlier attempt left survives or is decoded, then writes X's synced boundary entry;
    3. writes the boundary record;
    4. records the configuration ID last;
    5. opens the store through G4 (`Finished::Open`).
    Refused pins (`Finished::Refused`) hand back the `Handover`, its state still synced, so the node can retry with another peer's pins. The node's own mistakes are `Error::Handover`.
  - **Memory (Y5 step 8):** the blocks and the history are on disk. Only CW's archive index grows with the span: 32–48 bytes per block, and 64 while its key table doubles. Per-file costs also grow. The requested heap for the archive and history work stays below 64 MiB + 96 bytes per block of the larger of this and an earlier attempt's span: under 448 MiB at `SPAN_MAX`. It excludes all of QMDB's memory for the state: Y1's buffers, and its index, bitmap, grafted tree and their rebuild scratch, which grow with accounts and retained operations. `handover_memory_is_bounded` measures it phase by phase on real files.
- Serving a sync (Y6): `Store::sync_offer()` gives the published tip's header and the `Offer` at it (`State::offer()`: r, o, w and [s, e)). `State` and `Store` implement CW's sync `Source` over the committed database, so a store shared under its lock (`Arc<AsyncRwLock<Option<Store>>>`) serves a syncing node through CW's wrappers, and keeps serving X's operations after it commits past X. Pins come from `History::pins(b)` and backfill responses from `Store::retained`.
- `Store::state_inputs(account)` (by account hash; it proves the account's tagged balance key, A2) and `Store::receipt_inputs(height)` copy a proof's inputs out of the store in one read at the published tip (P1, P4): the tip's header bytes as the anchor; for state, the canonical root and CW's present-value or absence proof (`StateInputs`, `StateEvidence`); for receipts, the block's header bytes and receipts and, below the tip, its history MMR proof at the tip's size (`ReceiptInputs`). A height above the tip, below the archive's floor and no longer held, or whose MMR leaf is pruned is `Expired`, never corruption. The job owns the copies, so later commits and pruning cannot affect it.
- `Error::Corrupt` means the node halts; Commonware's corruption errors (WAL, MMR, QMDB, boundary record) map to it with their context, as do the retained-block archive's. `Block`, `Header` (the wallet-trust HeaderV1 prefix only) and the WAL entry are provisional until the execution and protocol specs (storage spec O-S4).

## Invariants

- Execution is deterministic: no floating point, no wall-clock time and no hash-map iteration order in state.
- Every node holds state in exactly one QMDB instance: `current::ordered::variable`, MMR family, SHA-256, 32-byte chunks, 32-byte keys, values of 1..=4,096 bytes through the codec, default `merkleize`, no commit metadata (Q1). The translator, strategy and buffers are node-local and never change a root.
- A block's changes are one batch; unfinalized blocks are merkleized, never applied (Q2, Q3).
- State proofs prove against the present root only (Q6). `state::Encoding` is the value encoding every proof verifies with.
- History leaf i is the block digest of height i; the header at height h carries the root over h leaves. History proofs are built at the anchor's size, never at the current size (M4).
- A block is certified only after it is executed, all three header roots are checked and it is synced to the WAL (G1).
- A finalized block is committed only after its parent, behind one boundary record written before either store moves; the published tip moves only after both stores commit, and never backward (G2, G3).
- After any stop, both stores are recovered to the boundary record before the WAL is replayed and anything is published; a store at neither the record's height nor its parent's, a complete MMR leaf past the record, a WAL block above it with a missing parent, or a finalization that conflicts with the committed chain halts the node (G4).
- A delivered finalized block is acknowledged only after it is committed, and delivering it again changes nothing (G5).
- The WAL holds at most `MAX_PENDING_BLOCKS` speculative blocks and `MAX_PENDING_BYTES` above the committed height, plus one delivered finalized block.
- The WAL keeps blocks from h − 1 up, where h is the committed height.
- A WAL entry has a kind: 0 for a block certified through G1, and 1 for a synced boundary entry, which holds X's header and receipts with no changes (Y5). A synced entry is never executed or re-applied. At restart the state must already be at its root, and a synced entry above the boundary, one with changes, or an unknown kind is corruption.
- The retained-block archive holds every committed block from its durable floor to the committed height and nothing above it. Restart rewrites the committed block's entry from the WAL if a stop came before it was written, and halts on a missing floor record, an entry above the committed height, one at it that differs from the WAL's or is under another digest, or any hole from the floor up (R3, G4).
- The storage configuration ID encodes the archive's layout, the WAL entry's layout and what places data on disk (the archive's section of 2¹⁶ heights, the history's journal blob and the state log's section of 2¹⁶ items each, each paged journal's page size, whether compression is on, from one constant, the bounds stored frames are read and replayed with, the boundary record's layout, and a storage format version, bumped for any other change to what is stored or how it is read back), so a data directory created before either layout, or with other values, refuses to open; it is recreated, never backfilled (Q1).
- A node's retention rule keeps at most `SPAN_MAX` heights (storage keeps up to one pruning period more; R3), so a syncing node's span at any honest node's tip is within `SPAN_MAX` (Y5).
- A handover writes the configuration ID only after every store holds X, so a stop part-way never opens; the handover is redone (Y5). It reuses what an earlier attempt left only under the same staging marker, so a binary with another configuration ID never opens an unfinished handover's files (Y5 step 0).
- A certified block's header bytes and receipts are also held in memory until it commits, bounded with the WAL by `MAX_PENDING_BYTES`.
- Corruption stops the node; it is never treated as missing data or as success.

## Vectors

- `vectors/state-genesis-root.json`: the storage configuration ID, a fixed genesis set, its canonical root and `state_root`.
- `vectors/history-root.json`: history roots over 0, 1, 2, 3, 7 and 64 leaves (M1).

Regenerated only with a spec change (`cargo nextest run -p kestrel-execution --run-ignored only regenerate_vectors`).

## Features

- `test-utils`: `store::testing`, the store's fixtures (seeded blocks with correct roots, a test store and its commit steps) for other crates' tests. Never enabled in a release build: release binaries are built per package (`-p`), and CI job `release_has_no_test_utils` fails if `kestrel-node` or `kestrel-cli` resolves it (M1 PR 2 plan, D-3).
