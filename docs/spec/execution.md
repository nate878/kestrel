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
- **Balance leaf**: the account's record under its account hash.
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

## Rules

### Accounts (A)

A1. Account records are decoded exactly. A malformed record, a flag that disagrees with the key record's presence, or a key record whose keys do not hash to its account is corruption.
- Proved by: unit tests `balance_leaf_roundtrip`, `malformed_record_is_corruption` (one case each).

### Transfer validity (V)

A block is invalid if any of its transactions fails any of these checks. Each check runs on the state left by the transactions before it in the block.

V1. The transaction decodes (protocol P1), with this chain's `chain_id` and `tx_type` transfer.
- Proved by: unit test `refuses_other_chain_and_reserved_types`.

V2. `recent` is the digest of an ancestor of this block, genesis included, whose `timestamp_ms` is less than 600,000 ms before this block's. It depends only on the block's own ancestry, never on what the node has finalized, pruned or synced. BV1's 50 ms spacing bounds the candidates to 12,000.
- Proved by: unit tests `recent_window` (the edges at 599,999 and 600,000 ms) and `recent_must_be_ancestor` (a sibling's digest is refused); sim scenarios `m1_catch_up` (the same verdicts on a fork and after a restart) and `m1_state_sync` (and after a state sync).
- **Why an ancestor, not a finalized block:** the design names a recent finalized block. Validity cannot depend on each node's knowledge of finality, and once a block is finalized, so is every ancestor. So every finalized block's references are finalized blocks, as the design intends.
- **Lookup:** the node keeps (digest, parent digest, height, `timestamp_ms`) for the committed blocks of the last hour, and for the unfinalized blocks whose executed states are in G1's cache or in the ancestry walk under way. The entry is evicted with its state. It walks parent links from the block's parent until a block is 10 minutes older than the block being checked. At restart it rebuilds the committed entries from the retained archive. Unfinalized ancestors come from marshal's ancestry stream (decision 0034). M1 keeps the last hour (decision 0033), so the archive covers every window a block it can still certify can name. A synced node backfills the same headers (storage Y3).
- **Missing entries:** unfinalized ancestry comes through AP5, and stays pending while it is fetched. A committed ancestor inside the retained hour that is absent from the archive is corruption.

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

BV2. When Commonware asks the application to verify a block, it also requires `timestamp_ms` to be at most 1 s ahead of and at most 10 s behind the runtime's clock (CW `Clock::current`, simulated under the deterministic runtime). Outside the window, `verify` stays pending and never answers false, since Commonware reserves false for blocks that are permanently invalid (CW `consensus/src/lib.rs:186-206`). A block ahead is judged once the clock reaches it. A block behind stays pending until consensus drops the request. `Store::certify`, restart replay (G4) and finalized delivery (G5) never read a clock.
- Proved by: unit test `proposal_time_window` (pending outside the window, then true once a block ahead comes in range); sim scenario `m1_catch_up` (a node catches up through day-old finalized blocks).

BV3. A finalized block that fails execution stops the node.
- Proved by: unit test `finalized_invalid_block_stops`.

### The application (AP)

The application is what Commonware's coded marshal calls (CW `marshal/coding/marshaled.rs`).

AP1. `propose(context)` builds on the parent the context names (BP) and embeds the context. It returns the block only after `Store::certify` (storage G1) has executed it and checked its roots, and returns nothing if that fails. Marshal certifies a node's own proposal without calling `verify`, once its own copy of the block is durable (CW `marshal/application/build.rs:225-268`, `gates.rs:224-255`), so this is the proposer's G1 gate. `propose` writes nothing durable.
- Proved by: unit test `propose_is_cancellation_safe`; sim scenario `m1_finalize_after_execution`.

AP2. `verify(context, block)` answers:
- **true** only once BV1 and BV2 hold, the embedded context equals the context Commonware passes, and `Store::certify` has executed the block and checked its roots;
- **false** only for a block that is permanently invalid: BV1 or V fails, a root differs, or its branch does not descend from the committed block;
- **pending** while its ancestry back to the committed block is still being fetched (AP5), or while BV2's window is not met.
An I/O error stops the node (storage spec, Failure handling).

This holds on the live path and on certification from the embedded context. On the latter, Commonware passes the block's own context. It rests on the notarization's 2f + 1 voters, at least f + 1 of them honest and checking that context live (CW `marshal/coding/marshaled.rs:521-525`). Commonware's inferred re-proposal shortcut (`marshaled.rs:569-592`) applies only at an epoch boundary, and M1's single epoch has none. Commonware resolves the finalize gate only when `verify` is true and marshal's copy of the block is durable (CW `marshaled.rs:499-507`; decision 0034). Because `tx_root` hashes exact bytes (protocol P4), the block executed under a header digest is exactly the candidate marshal stored. So every finalize vote, the proposer's included (AP1), rests on G1 and a durable block (consensus B3).
- Proved by: sim scenario `m1_finalize_after_execution`. The harness's B3 check runs at every finalize release: on the proposer's path, on the embedded-context path, with marshal's store blocked or failing, with an executed state evicted, with a `verify` cancelled mid-certification, and with a crash before commit or before marshal's acknowledgement. Unit test `verify_verdicts` covers one case per verdict, including a wrong embedded round and a wrong parent view.

AP3. Every finalized block from marshal goes to `Store::deliver` (storage G5), which commits it, executing it again only if its state is not cached. The node acknowledges marshal's update only after two things: the call has succeeded, and the voter has reported a finalization whose round is at or above the block's context round. Genesis counts as round zero and needs no report. Simplex's reporter goes to both marshal and the application, and acknowledgements wait outside the delivery and `Store` tasks. A lagging voter obtains finalizations through Simplex's own catch-up: the certificate paths patch 3 keeps for lagging validators (consensus spec). Draining G5 behind a voter that trails marshal is unverified at the pin, and is tested. The second condition keeps marshal's pruning behind every finalize vote the voter can still release (decision 0034, Pruning and the finalize vote's release). At restart, `Store::open` recovers (G4). None of them reads a clock. All `Store` calls run on one task, in arrival order, and that task never waits. Waits for a parent or the clock happen before a call is queued.
- **Startup:** at every start, after G4 and before any delivery, the node starts Simplex with `Floor::Finalized` set to F. F is the finalization of the highest finalized block marshal holds a certificate for, searched down from marshal's latest finalized block (`get_info(Latest)`, then `get_finalization`; CW `marshal/core/mailbox.rs:694-735`). It is at or above the committed block, and its ancestry includes that block: a repaired block without its own certificate is covered by its certified descendant. With none above genesis, the node uses `Floor::Genesis` at height 0, and anywhere else it halts as corrupt. If marshal's anchor is below a handover's X, the node first installs marshal's floor again from X's finalization in the WAL's kind-1 entry (storage Y5 step 4). It then waits until marshal's anchor is X's block, durable, with its processed cursor at X − 1 or above (`get_anchor`, CW `mailbox.rs:753`). Simplex then starts from a floor at or above X, and its startup report releases X's acknowledgement through G5. If marshal cannot obtain X's block because peers have pruned it, the node stops and reports it, and the operator syncs again to a newer X (Y5). Simplex applies and reports that floor before it replays or votes, and never rolls back below a journaled one (CW `simplex/actors/voter/actor.rs:1135-1145`). Marshal's own floor is set only at a state-sync handover, to X, before Simplex first starts (network C3, decision 0033 PR 8). Every later start passes a floor at or above X. So the voter never votes at or below a view marshal may have pruned. G5 delivery runs alongside the voter, which is running and able to release acknowledgements.
- Proved by: sim scenarios `m1_catch_up` (including more than `max_pending_acks` blocks behind with no new finalization, and genesis delivery), `finalize_release_during_marshal_prune` (B3's per-release check, including a losing fork and a candidate written below marshal's prune floor) and `m1_state_sync` (a crash after Y5 makes X openable and before marshal installs its floor; one after the install, at X − 1 with X unacknowledged, and before Simplex syncs it; a restart after peers prune X's block; then B3 at every release), `m1_deep_rebuild` (both rebuild paths with marshal's finality stale and a full acknowledgement window), and `m1_restart_after_repaired_commit` (a crash after committing a repaired block with no certificate of its own; the restart drains the acknowledgement window with no new finality).

AP4. A watcher sleeps 1 s at a time on the runtime's timer, which is monotonic under Tokio and simulated under the deterministic runtime, and reads `Clock::current` after each sleep. If the clock moved backward, or forward more than 1 s beyond the sleep, the node abstains for 60 s of the timer: `verify` stays pending and `propose` returns nothing. Then it resumes. The design's "stops voting until it is back in range" becomes a fixed pause, so a forward jump on every node at once cannot halt the chain.
- **What the pause gates:** the pause gates what BV2 gates: `verify`, and so the finalize vote on any block not yet verified, and proposals. A vote on a block verified before the jump was judged with the good clock and goes out unchanged. Coded notarize votes attest shards, not time, so they continue. This narrows the design's "stops voting" to the votes the clock informs (decision 0033). Stopping every vote would need a Commonware patch.
- **A late wake:** a timer wake more than 1 s late looks like a forward jump and also pauses the node. A node stalled that long should not vote on clock-judged blocks either.
- **A backward step on every node:** proposals then wait until the clocks pass the last block's time (BP1), because block time never goes back.
- Proved by: unit test `clock_jump_abstains`; sim scenario `m1_committee_clock_jump` (every clock jumps 1 hour forward and finality resumes after the pause; every clock steps 1 minute back and finality resumes once the clocks pass the last block's time).


AP5. `propose` and `verify` never assume the parent's executed state is cached. It may have been evicted, or lost in a restart. Simplex can also restore a parent's certification from its journal without asking the application again (CW `simplex/actors/voter/actor.rs:1180-1183`, vendored). When a state is missing, they take the ancestry from marshal's stream back to the committed block, outside the `Store` task (CW `marshal/coding/marshaled.rs:465-469`). When the `Store` task takes the work, it checks the branch against the committed block as it is then. Ancestors committed in the meantime are skipped. A candidate that is itself now committed reuses its committed result instead of being executed again, and still answers true only once AP2's context check, BV2's window and AP4's pause allow. A branch that conflicts with the committed block answers false. Then storage G1 executes the missing ancestors in order and holds every unapplied layer until the block's roots are computed. Ancestry that is not yet available keeps `verify` pending. A node whose committed block is more than 64 heights below marshal's latest finalized block catches up through G5 first. It checks this before a rebuild starts and at each fetched ancestor. A `propose` returns nothing, and a `verify`, including a walk under way, stops and stays pending. This caps how far a node's commits may trail what its marshal knows to be finalized. It does not bound a rebuild. The gap between marshal's finality and the committee's, and the committee's unfinalized depth, remain decision 0034's residual.
- Proved by: sim scenario `m1_restart_with_empty_cache` (a restart with a journal-certified parent and an empty cache, then again with an evicted grandparent, and a node 1,000 heights behind that catches up through G5 with bounded memory); unit tests `evicted_state_executed_again`, `tip_moves_during_ancestry_fetch` (the committed block advances on the same branch, on a sibling, and to the candidate itself, including during the clock pause, when `verify` stays pending).

### Block production (BP)

BP1. The leader builds on the parent Commonware gives it. It waits until its clock reaches the parent's `timestamp_ms` + 50, then uses its clock as `timestamp_ms`.
- Proved by: unit test `proposal_timestamp`.

BP2. It takes transactions from its pool by tip per byte, highest first, then by arrival. It keeps each sender's nonces consecutive, skips any transaction that fails V on the running state, and stops at `MAX_TXS` or `BLOCK_MAX`. An empty block is valid.
- Proved by: unit test `builds_valid_blocks` (every built block passes BV1); sim scenario `m1_transfers_finalize`.

### Determinism (D)

D1. Execution uses no floating point, no clock and no hash-map iteration order. A block executed twice, or on two nodes, gives the same bytes.
- Proved by: unit test `execution_is_deterministic` (replays a 1,000-block chain twice and compares every root); sim scenario `m1_transfers_finalize` (all validators publish the same roots).

## Failure handling

| Event | Behaviour |
| --- | --- |
| Proposal fails BV1, V or a root | `verify` answers false; the voter times out the view |
| Outside BV2's window, ancestry still being fetched | `verify` stays pending (AP2) |
| A storage error | Stops the node (storage spec, Failure handling) |
| Clock jump | The node abstains for 60 s (AP4) |
| Finalized block fails execution | Corruption: the node stops (BV3) |
| Malformed account record | Corruption: the node stops (A1) |
| Arithmetic overflow | The transaction is invalid (V6) |

## Security argument

- **No replay:** the nonce rises with every included transaction (E1), and V2 bounds a transaction's life to 10 minutes, so a signed transaction is included at most once and never after its window.
- **Only the owner spends:** V4 and V5 tie a spend to the keys that hash to the address, and the keys can be stored only once.
- **Supply:** E3 burns fees and moves tips, and every change appears in a receipt (E4), so supply changes only by burned fees.
- **Determinism:** D1 and the storage spec's commit rules give every node the same roots, so certificates finalize one state.

Assumptions: the crypto spec's composite signature is unforgeable, and SHA-256 is collision resistant.

## Test plan

Each rule names its proving tests.

## Notes for other specs

- **Storage:** decision 0034 moves unfinalized blocks to marshal's cache. G1 writes nothing durable, and a kind-0 WAL entry, written at commit (G2 step 1), becomes `(kind, block bytes, changes, receipts)`, replacing O-S4's header-only form.
- **Storage:** a kind-1 entry (Y5's synced boundary) holds X's header, receipts and verified finalization, and no changes (storage Y5 step 4). The balance leaf and key record replace S4's provisional records. Both changes alter the configuration ID.
- **Wallet-trust:** a balance proof proves the balance leaf. The tip receipt has `tx_type` `0x0000` and no sender, so H5 credits only its recipient. Its zero sender cannot match an address hash without a SHA-256 preimage.

## Open questions

- Settled 2026-12-12 by the owner:
  - **O-E1:** the fees in F2 are testnet placeholders, revisited in M3.
  - **O-E2 (account deletion):** decided in M3, not before. M1 never deletes.
  - **O-E3 (the WAL's speculative bound):** removed by decision 0034. Unfinalized blocks live in marshal's cache, and nothing refuses certification for space.

## Changelog

- 2026-12-12: first draft for M1 (decision 0033).
- 2026-12-12: revised after Codex's spec review (`prompts/reviews/m1-specs-codex-findings.md`).
