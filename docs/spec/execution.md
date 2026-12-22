# Spec: execution

Status: draft (M1)
Owner approval: pending

## Purpose

The ledger: what an account holds, when a transaction is valid, what it changes, what it costs, and when a block is valid. Execution is a pure function of the parent state, the block and the chain's genesis parameters, so every honest node computes the same state root.

## Scope

**Covers:** account records (A), transfer validity (V) and effects (E), fees (F), block validity (BV), the application Commonware calls (AP) and block production (BP), for M1's single epoch.

**Does not cover (owned elsewhere):**
- byte layouts of transactions, headers, blocks and genesis (protocol spec);
- committing, publishing and recovering blocks and state (storage spec G, Q);
- pool admission and transaction relay (network spec);
- staking, epochs past 0, committee changes, rewards, slashing and account deletion (M3 and later);
- transaction types other than transfer (reserved in the protocol spec).

## Definitions

- **Account hash**: an address hash (crypto spec, Addresses).
- **Balance leaf**: the account's record under `H("KESTREL-BALANCE", account hash)`.
- **Key record**: the account's stored keys, under `H("KESTREL-KEYS", account hash)`.
- **Parameters**: `fee_per_byte`, `sig_fee`, `creation_fee`, the payouts and L, all from the genesis body (protocol spec). They change only with a new genesis.
- **Leader of a round**: the member Commonware's pinned elector chooses for the round (consensus spec O-C6).
- **Context**: the block's embedded Commonware context (protocol spec, Block).
- **Payout of a block**: the genesis payout of the committee member whose key is the context's leader.

## State and formats

### Balance leaf (32 bytes)

`version = 0x01 ‖ flags u8 ‖ 6 zero bytes ‖ balance u64 ‖ nonce u64 ‖ 8 zero bytes`

`flags` bit 0 means the key record is stored, and a key record exists exactly when it is set. Every other bit, and every reserved byte, is zero. Anything else is corruption.

### Key record (1,379 bytes)

`version = 0x01 ‖ suite u16 = 0x0001 ‖ composite public key [1,344] ‖ recovery fingerprint [32]`

The key record is apart from the balance leaf so that balance proofs stay small (wallet-trust spec). Both are QMDB values under scheme 1 (storage spec Q1).

### Genesis state

Each genesis account becomes a balance leaf with nonce 0, plus its key record if its genesis entry carries keys. A payout absent from the accounts gets a balance leaf with balance 0.

### Receipt

The wallet-trust spec's provisional receipt, adopted unchanged: one per transaction, in block order, with `status = 0`. `fee_paid` is the transaction's whole cost (F1), tip and creation fee included. A block in which any tip was paid ends with one tip receipt:

`tx_id = H("KESTREL-TIPS", height u64)`, `status = 0`, `tx_type = 0x0000`, a zero sender (none), nonce and fee zero, `recipient` = the block's payout, `amount` = the sum of the block's tips, `reference = 0`.

### WAL entry

The storage spec's write-ahead log holds one entry per height, in CW's codec: `(kind u8, header bytes, changes, receipts, finalization bytes)`. It is read with the storage Limits row's block bounds, which come from the protocol crate, and a finalization of at most `FINALIZATION_MAX` = 315,627 bytes: CW's encoding of a 130-byte proposal and Patch 2's certificate for 127 members (`kestrel-consensus`; decision 0036).
- **Kind 0, a finalized block,** written at commit (storage G2 step 1): its header, changes and receipts, with no finalization.
- **Kind 1, X's synced boundary entry** (storage Y5 step 4): X's header and receipts, with no changes, and X's verified finalization. The finalization's coded commitment must name X's header digest. It is never executed or re-applied (storage G4).

Any other kind, kind 1 with changes or with a finalization that does not name its header, and kind 0 with a finalization, are malformed frames, so corruption. So is a kind-1 entry that is not the WAL's oldest, since the handover writes it into an empty WAL, and an entry over `MAX_ENTRY_BYTES`, the bound the commit refuses blocks over.
- Proved by:
  - unit tests `wal_entry_kinds_decode_strictly`, `synced_entry_after_another_entry_is_corrupt`, `oversized_wal_frame_is_corrupt`, `synced_entry_at_the_finalization_bound`, `finish_refuses_a_finalization_of_another_block`, `handover_opens_at_x` (AP6's finalization until G2 step 5 prunes the entry) and `synced_finalization_across_a_crash_at_x_plus_2`;
  - consensus `finalization_names_its_block` and `malformed_finalization_names_no_block`;
  - sim `coded_stack_finalizes_loaded_blocks`: every real finalization names its block.

## Rules

### Accounts (A)

A1. Account records are decoded exactly. A malformed record, a flag that disagrees with the key record's presence, or a key record whose keys do not hash to its account is corruption.
- Proved by: unit tests `balance_leaf_roundtrip`, `malformed_record_is_corruption` (one case each).

A2. Every state key is `H(tag, …)`: one tag per record kind, no tag a prefix of another, and no raw keys. The tags are `KESTREL-BALANCE` (balance leaf) and `KESTREL-KEYS` (key record). M3's staking records follow the same rule (decision 0035).
- Proved by: unit tests `state_tags_are_unique` (kestrel-protocol; lists every tag) and `every_state_key_is_tagged` (every key genesis and execution write).

### Transfer validity (V)

A block is invalid if any of its transactions fails any of these checks. Each check runs on the state left by the transactions before it in the block.

V1. The transaction decodes (protocol P1), with this chain's `chain_id` and `tx_type` transfer.
- Proved by: unit test `refuses_other_chain_and_reserved_types`.

V2. `recent` is the digest of an ancestor of this block, genesis included, whose `timestamp_ms` is less than 600,000 ms before this block's. It depends only on the block's own ancestry, never on what the node has finalized, pruned or synced. BV1's 50 ms spacing bounds the candidates to 11,999, and the headers a lookup reads to 12,000: the first one outside the window is read to learn that it is.
- Proved by: unit tests `recent_window` (the edges at 599,999 and 600,000 ms), `recent_must_be_ancestor` (a sibling's digest is refused) `replayed_ancestor_held_to_recent` (an ancestor executed again from ancestry) and `walk_stops_at_the_oldest_retained` (the oldest retained ancestor after a prune, and an empty block); sim scenarios `m1_catch_up` (the same verdicts on a fork and after a restart) and `m1_state_sync` (and after a state sync).
- **Why an ancestor, not a finalized block:** the design names a recent finalized block. Validity cannot depend on each node's knowledge of finality, and once a block is finalized, so is every ancestor. So every finalized block's references are finalized blocks, as the design intends.
- **Lookup:** the walk follows parent links from the block's parent through the blocks this certification executes, then G1's cache, then the store's index of committed headers (digest, parent, `timestamp_ms`) for the 12,000 heights up to the committed one. The index is extended at commit and rebuilt from the retained archive at open (R3 keeps those heights). Unfinalized ancestry comes through AP5. A committed height the walk needs that the index lacks is corruption (decision 0038).
- Proved by: the tests above, and `recent_index_rebuilt_at_open`, `index_rebuild_refuses_broken_links` and `index_covers_the_archive_after_handover`.

V3. The sender has a balance leaf, `nonce` equals its nonce, and that nonce is below 2⁶⁴ − 1.
- Proved by: unit tests `nonce_must_match`, `nonce_overflow_refused`, `no_double_spend_across_blocks` (the same transaction in a later block is refused).

V4. With no stored key record, `keys_flag` is 1 and the keys hash to `sender` as a wallet account (crypto A1). With a stored key record, `keys_flag` is 0.
- Proved by: unit tests `first_send_keys_must_hash_to_sender`, `keys_only_once`.

V5. The signature verifies, both halves, under the stored or supplied keys and `ctx(tx, chain_id)`.
- Proved by: unit test `bad_signature_refused`; the crypto spec's vectors.

V6. `max_fee_per_byte` ≥ `fee_per_byte`, and `amount` + cost ≤ the sender's balance, where cost is F1's. All arithmetic is checked; an overflow makes the transaction invalid.
- Proved by: unit tests `fee_cap_below_rate_refused`, `cannot_overspend`, `overflow_refused`.

### Effects (E)

E1. The sender's balance falls by `amount` + cost, its nonce rises by one, and supplied keys become its key record.
- Proved by: unit test `transfer_effects`.

E2. The recipient's balance rises by `amount`. If it has no balance leaf, one is created with nonce 0 and no keys. A transfer to oneself changes only the fee and nonce.
- Proved by: unit tests `creates_recipient`, `self_transfer`.

E3. The byte fee, the signature fee and any creation fee are burned. The block's tips are summed and credited once to the block's payout, after its last transaction, with checked arithmetic.
- Proved by: unit test `fees_burned_tip_paid` (supply falls by exactly the burned amount).

E4. Every transaction yields its receipt, and a block with tips yields the tip receipt last, so every balance change names its account as sender or recipient (wallet-trust H5).
- Proved by: unit test `receipts_name_every_balance_change`, including the cases where sender, recipient and payout coincide.

E5. A block's changes are the final value of every key it touched, each once (storage spec Q2).
- Proved by: unit test `changes_are_final_values`.

### Fees (F)

F1. cost = `tx_len` × `fee_per_byte` + `sig_fee` + `tip`, plus `creation_fee` when the recipient has no balance leaf.
- Proved by: unit test `cost_formula`.

F2. The parameters come from genesis. The rate is fixed, and `max_fee_per_byte` exists so that an adjusting base fee can switch on by upgrade. Testnet placeholders, revisited in M3 (owner, 2026-12-12): 1 KSTL = 10⁹ base units; `fee_per_byte` = 1,000; `sig_fee` = 100,000; `creation_fee` = 30,000,000. A plain transfer costs 2,762,000 base units, about 0.0028 KSTL.
- Proved by: vector `vectors/protocol-genesis.json`.

### Block validity (BV)

BV1. A block is valid only if:
- its header has version 1, this chain's `chain_id`, height one above its parent's, epoch ⌊height / L⌋, a `timestamp_ms` at least 50 ms after its parent's, the parent's digest and a zero `next_committee`;
- its header's `context_digest` equals `H("KESTREL-CONTEXT", context bytes)`, on every path that executes a block;
- its context's round is in this epoch, its leader is the pinned elector's leader for that round and a committee member, and its parent commitment names the header's parent;
- it holds at most `MAX_TXS` transactions and `BLOCK_MAX` bytes;
- every transaction is valid (V);
- `tx_root`, `receipts_root`, `state_root` and `history_root` equal what executing it gives.
- Proved by: unit tests `block_validity` (one refusal per item); sim scenario `m1_transfers_finalize`.

BV2. When Commonware asks the application to verify a block, it also requires `timestamp_ms` to be at most 1 s ahead of the runtime's clock (`Clock::current`, simulated under the deterministic runtime), on arrival and again before answering, as the wall clock can step back. A block further ahead stays pending until its time is within 1 s of the clock, never false, since Commonware reserves false for permanently invalid blocks. There is no lower bound: a block of any age, such as one certified after a restart, waits only on AP4 and AP5, and is judged on BV1 and AP2 (decision 0050). `Store::certify`, restart replay (G4) and finalized delivery (G5) never read a clock.
- Proved by: unit tests `proposal_time_window` (pending while ahead, then true once in range) and `old_block_verifies` (a block 20 s behind verifies at once); sim scenarios `m1_catch_up` (a node catches up through day-old finalized blocks) and `m1_stall_restart_leaves_its_view` (a member restarted 20 s into a finality stall reports, after its store executed blocks, the certification of a block built over 10 s before, then votes in a later view; with the old bound it fails at seed `0xb2`).

BV3. A finalized block that fails execution stops the node.
- Proved by: unit test `finalized_invalid_block_stops`.

### The application (AP)

The application is what Commonware's coded marshal calls. Marshal owns blocks and their durability; the application owns execution and state (decision 0034).

AP1. `propose(context)` builds on the parent the context names (BP), embeds the context, and returns the block only after the store has certified it (storage G1): every certification check, with the build's own execution as the ledger's run (decision 0042). It writes nothing durable.
- Proved by: unit tests `propose_is_cancellation_safe`, `build_executes_once`; sim scenario `m1_finalize_after_execution`.

AP2. `verify(context, block)` answers true once BV1 and BV2 hold, the embedded context equals the one Commonware passes, and `Store::certify` has executed the block and checked its roots. It answers false only for a permanently invalid block (BV1 or V fails, a root differs, or the branch conflicts with the committed block), and otherwise stays pending.
- Proved by: unit test `verify_verdicts` (one case per verdict, including a wrong embedded round and parent view); sim scenario `m1_finalize_after_execution`, whose harness checks B3 at each certification (the block is executed and in marshal's cache or finalized archive) on the proposer's and the embedded-context paths, with marshal's store blocked or failing, a state evicted, a `verify` cancelled and a crash before commit.

AP3. Every finalized block marshal delivers goes to `Store::deliver` (storage G5), and the node acknowledges it once the call succeeds. `Store` writes run one at a time, in the order they take the store's write lock, each as a task of the node's context, so a caller dropped or aborted never cancels one; none reads a clock.
- Proved by: sim scenarios `m1_catch_up`, genesis delivery included, and `m1_stall_recover` (no certification misses its view's deadline during or after the stall, except the restarted member's within its allowed window; decisions 0042 and 0056).

AP4. A watcher sleeps 1 s at a time on the runtime's timer and reads `Clock::current` after each sleep. If the clock moved backward, or forward more than 1 s beyond the sleep (a late wake included), the node pauses for 60 s of the timer: `verify` stays pending and `propose` returns nothing, while votes on blocks already verified and coded notarize votes continue (decision 0033).
- Proved by: unit test `clock_jump_abstains`; sim scenario `m1_committee_clock_jump` (every clock jumps 1 hour forward and finality resumes after the pause; every clock steps 1 minute back and finality resumes once the clocks pass the last block's time).

AP5. When a parent's executed state is missing (evicted, lost in a restart, or certified from Simplex's journal), `propose` and `verify` fetch the ancestry from marshal back to the committed block, outside the `Store` task, and G1 executes it in order; a candidate already committed reuses its result, still under AP2's checks. While the committed block is more than 64 heights below marshal's latest finalized block, `propose` returns nothing and `verify` stays pending, a walk under way included, and the node catches up through G5.
- Proved by: sim scenario `m1_restart_with_empty_cache` (a journal-certified parent with an empty cache, an evicted grandparent, and a node 1,000 heights behind); unit tests `evicted_state_executed_again`, `tip_moves_during_ancestry_fetch` (the committed block advances on the same branch, on a sibling and to the candidate, during the clock pause included).

AP6. At every start, after G4, Simplex starts from the newer of marshal's newest finalization and the kind-1 WAL entry's (storage Y5), or from genesis with neither. Marshal starts from CW's floor start at the newer of that entry's finalization and its own newest at or below the committed height less `max_pending_acks` (else at or below the committed height), and from genesis only with neither (decision 0047).
- Proved by: unit test `marshal_starts_from_its_floor_once_it_holds_a_finalization`; sim scenarios `m1_state_sync` (restarts before and after marshal installs X) and `m1_restart_after_repaired_commit` (a torn marshal sync keeps a committed block without its finalization).


### Block production (BP)

BP1. The leader builds on the parent Commonware gives it. It waits until its clock reaches the parent's `timestamp_ms` + 50, then uses its clock as `timestamp_ms`.
- Proved by: unit test `proposal_timestamp` (`kestrel-node`).

BP2. It takes transactions from its pool by tip per byte, highest first, then by arrival. A sender's transactions at one nonce are offered in the same order. It keeps each sender's nonces consecutive, skips any transaction that fails V on the running state, and stops at `MAX_TXS` or `BLOCK_MAX`. An empty block is valid.
- Proved by: unit tests `builds_valid_blocks` (every built block passes BV1 and certifies, and invalid candidates are skipped), `order_by_tip_per_byte`, `order_keeps_nonces_consecutive`, `same_nonce_highest_tip_first` and `builder_stops_at_block_limits`; sim scenario `m1_transfers_finalize`.

BP3. A leader builds its block empty when the block's height less the store's committed height exceeds K = 256 (F6; decision 0038). Validity is unchanged.
- Proved by: unit test `empty_past_k` (heights K and K + 1 above the committed block, and again after a restart).

### Determinism (D)

D1. Execution uses no floating point, no clock and no hash-map iteration order. A block executed twice, or on two nodes, gives the same bytes.
- Proved by: unit test `execution_is_deterministic` (replays a 1,000-block chain twice and compares every root); sim scenario `m1_transfers_finalize` (all validators publish the same roots).

## Failure handling

| Event | Behaviour |
| --- | --- |
| Proposal fails BV1, V or a root | `verify` answers false; the voter times out the view |
| A block more than 1 s ahead of the clock | `verify` stays pending until its time is within 1 s of the clock (BV2) |
| Ancestry still being fetched | `verify` stays pending (AP5) |
| A storage error | Stops the node (storage spec, Failure handling) |
| Clock jump | The node abstains for 60 s (AP4) |
| Finalized block fails execution | Corruption: the node stops (BV3) |
| Malformed account record | Corruption: the node stops (A1) |
| Arithmetic overflow | The transaction is invalid (V6) |

## Security argument

- **No replay:** the nonce rises with every included transaction (E1), and V2 bounds a transaction's life to 10 minutes, so a signed transaction is included at most once and never after its window.
- **Only the owner spends:** V4 and V5 tie a spend to the keys that hash to the address, and the keys can be stored only once.
- **Supply:** E3 burns fees and moves tips, and every change appears in a receipt (E4), so supply changes only by burned fees.
- **Finalizing:** every finalize vote, the proposer's included, follows G1, and marshal releases it only once its copy of the block is durable. `tx_root` hashes exact bytes (protocol P4), so the executed block is the stored one (decision 0034).
- **Determinism:** D1 and the storage spec's commit rules give every node the same roots, so certificates finalize one state.

Assumptions: the crypto spec's composite signature is unforgeable, and SHA-256 is collision resistant.

## Test plan

Each rule names its proving tests.

## Notes for other specs

- **Storage:** the WAL entry above replaces O-S4's provisional form (decision 0036). The balance leaf and key record replace S4's provisional records. Both changes alter the configuration ID.
- **Wallet-trust:** a balance proof proves the balance leaf. The tip receipt has `tx_type` `0x0000` and no sender, so H5 credits only its recipient. Its zero sender cannot match an address hash without a SHA-256 preimage.

## Open questions

- Settled 2026-12-12 by the owner:
  - **O-E1:** the fees in F2 are testnet placeholders, revisited in M3.
  - **O-E2 (account deletion):** decided in M3, not before. M1 never deletes.
  - **O-E3 (the WAL's speculative bound):** removed by decision 0034. Unfinalized blocks live in marshal's cache, and nothing refuses certification for space.

## Changelog

- 2026-12-12: first draft for M1 (decision 0033).
- 2026-12-12: revised after Codex's spec review (`prompts/reviews/m1-specs-codex-findings.md`).
- 2026-12-12 (owner's process rules): the acknowledgement hold and the startup waits of Codex rounds 7–10 removed; B3 is checked at certification; AP6 starts Simplex from marshal's newest finalization; Commonware line citations moved to decisions 0033 and 0034.
- 2026-12-12: A2, tagged state keys; the balance leaf moves off the raw account hash (Codex, M1 PR 2a; decision 0035).
- 2026-12-13 (M1 PR 2c2; owner): the WAL entry format. Kind 0 keeps the header, not the block bytes; kind 1 carries X's finalization, which must name X (decision 0036).
- 2026-12-13 (M1 PR 3a; owner): V2's lookup reads an in-memory index of the last 12,000 committed headers, replacing D-5's archive walk (decision 0038).
- 2026-12-13 (M1 PR 3c; owner): BP3, F6's empty-block rule with K = 256 (decision 0038).
- 2026-12-14 (owner, decision 0050): BV2 keeps only its 1 s-ahead bound, checked on arrival and before answering; the 10 s-behind bound, which left certification of an old notarized block pending forever, is dropped.
- 2026-12-14 (M1 PR 6d; owner's lean for decision 0047, for approval): AP6's marshal start is CW's floor start whenever marshal or the synced entry holds a finalization, so a restart never needs a pruned genesis.
- 2026-12-15 (M1 PR 7a; owner, decision 0052 D-2): BP2 offers a sender's transactions at one nonce by tip per byte, so a same-nonce replacement with a higher tip takes effect. Block validity is unchanged.
