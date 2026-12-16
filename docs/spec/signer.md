# Spec: signer

Status: draft (revised after Codex review)
Owner approval: approved 2026-12-12 (PR #50); risk O1 stays open

## Purpose

The signer decides when a validator may sign a consensus vote and what it keeps so that it never releases two conflicting votes. Kestrel keeps the safety work in Commonware Simplex's own vote journal and adds only what Commonware lacks:
- deterministic signatures, so a retry is byte-identical;
- a small signer record that detects a missing or older journal;
- permanent key retirement;
- key rotation through the offline authority key;
- halt detection.

This narrows risk O1 (cloned or rolled-back signing state can double-sign) but does not close it. O1 stays open with open finding F1 and the accepted gaps AR1–AR5. One path is closed (decision 0046): a vote made durable just before a crash, then a stop and a lost journal before the next vote. CW's replay does not report it, so K1 step 6 records it.

## Scope

**Covers:**
- the vote journal guarantees Kestrel relies on;
- what is signed and re-sent;
- the conflict table;
- the cross-view exclusions;
- the restart assumptions and the setup wizard's flush test;
- the signer record and key retirement;
- rotation;
- halt detection;
- the S5 test plan.

**Does not cover (owned elsewhere):**
- the composite signature context layout for votes, suite registry and canonical encodings (crypto spec);
- Patch 2's certificate format (consensus spec);
- the transaction envelope and the general genesis format (protocol spec);
- the committee freeze point, the handoff record and slashing evidence (staking and handoff spec, M3);
- release-key formats (wallet-trust spec).

**Not built:**
- coordinated restart (M4; see below);
- same-chain disaster recovery;
- proposer signatures (decision 0002);
- a Kestrel journal fix (F1 stays open until closed, decision 0004);
- machine binding of keys (decision 0005);
- native Windows validators (decision 0008);
- **open, needed by M2:** a validator that provisions on its own machine, publishes its public key, and binds in a later process once genesis exists. K8 forbids binding a reopened record (AR3), so this flow does not work yet. It is to be designed with O1 before M2 (decision 0054).

## Definitions

- **CW `path:line`**: a location in `commonwarexyz/monorepo` at `2a4fd93` (tag v2026.11.0). Voter paths are under `consensus/src/simplex/actors/voter/`; batcher paths under `consensus/src/simplex/actors/batcher/`.
- **Vote**: a Simplex `notarize(proposal)`, `nullify(round)` or `finalize(proposal)` signed by this validator's consensus key.
- **Vote kind byte**: Commonware's `Vote` wire tag: `0` notarize, `1` nullify, `2` finalize (CW `consensus/src/simplex/types.rs:227-242`).
- **View slot**: (chain ID, epoch, view). Two votes by one key conflict only if they are in the same view slot and their (kind, decoded subject) pair is a row of the D4 table.
- **Journal**: Simplex's write-ahead log, one Commonware segmented journal per epoch partition. The voter appends each artifact to the section numbered by its view (CW `voter/actor.rs:321-336`, `config.rs:208-212`).
- **Signer record**: the Commonware `Metadata` partition `signer` that holds the consensus key and its binding (format below).
- **Consensus key**: the validator's hot RFC 10073 MLDSA44-Ed25519 key, used for votes and the validator handshake.
- **Authority key**: the validator's offline standalone SLH-DSA-SHA2-128s key, from its own mnemonic. It signs rotation authorizations only.
- **Handoff record**: the durable record that establishes an epoch's frozen committee (staking and handoff spec).
- **W, Q**: an epoch's total frozen weight, and the quorum ⌊2W/3⌋ + 1.
- **Retire**: permanently stop a consensus key from signing on this machine and require a new key through rotation.

## State and formats

### Vote bytes (Commonware's encoding; Kestrel adds deterministic signing)

- **Signed subject** (CW `types.rs:197-205`):
  - notarize and finalize sign a `Proposal` = `Round` ‖ parent `View` ‖ payload (CW `types.rs:732-738`);
  - nullify signs a `Round`;
  - `Round` = epoch ‖ view (CW `consensus/src/types.rs:849-854`);
  - epoch and view are `UInt` varints (CW `consensus/src/types.rs:132-136`, `473-477`), and the decoder rejects non-canonical varints (CW `codec/src/varint.rs:490-491`);
  - the payload is Commonware's 100-byte coding commitment, `block digest ‖ coding root ‖ context digest ‖ coding config`, because Kestrel uses coded block spreading (CW `consensus/src/types.rs:957-979`). The block digest is defined in the wallet-trust spec.
- **Domain separation:** each kind signs under the namespace plus `_NOTARIZE`, `_NULLIFY` or `_FINALIZE` (CW `consensus/src/simplex/scheme/mod.rs:145-174`). Kestrel's Patch 2 scheme maps the namespace into the composite context with role `vote` (crypto spec).
- **Sent bytes:** the vote kind byte, then the Commonware encoding of the vote: subject ‖ `Attestation` (signer index, signature) (CW `types.rs:227-242`, `1157-1162`; `cryptography/src/certificate.rs:115-120`).
- **Signature:** the RFC 10073 MLDSA44-Ed25519-SHA512 composite.
  - The ML-DSA half uses FIPS 204's deterministic variant, rnd = {0}^32 (FIPS 204 §3.4; Algorithm 2 line 5).
  - RFC 10073 §3.2 step 4 calls `ML-DSA.Sign(mldsaSK, M', mldsa_ctx=Label)` without fixing rnd, and §10.2 adds no requirement on the components.
  - Ed25519 is deterministic.
  - The same key and subject therefore always give the same bytes (decision 0003).

### Signer record (Commonware `Metadata`, partition `signer`)

Commonware `Metadata` writes each sync to the older of two checksummed copies (CW `storage/src/metadata/mod.rs:24-30`, `storage/src/metadata/storage.rs:358-362`). If both copies fail validation, it returns `Corruption` instead of an empty store (CW `storage.rs:104-112`). Keys are Commonware `U64`; values are fixed-layout byte arrays, big-endian.

| Key | Name | Value layout | Written by |
| --- | --- | --- | --- |
| 1 | KEY | `suite: u16` ‖ `len: u16` ‖ `secret: [u8; len]`. For suite `0x0001` (MLDSA44-Ed25519-SHA512, provisional until the crypto registry), `len = 64` and `secret` = RFC 10073 §4 SerializePrivateKey (ML-DSA seed 32 ‖ Ed25519 private key 32). | K6, together with BINDING; K7, together with UNBOUND |
| 2 | BINDING | `chain_id: [u8; 32]` ‖ `voted: u8` (0 = no vote yet, 1 = voted) ‖ `last_voted_epoch: u64` (0 when `voted = 0`) | K6 and K8 (`voted = 0`), K3 (`voted = 1`) |
| 3 | UNBOUND | empty | K7; removed by K8 or K5 |

No other keys exist.
- **No record:** a node that does not vote. Whether a node votes is its configuration; a voter's record is never empty (decision 0040).
- **KEY with BINDING:** a voting key.
- **KEY with UNBOUND:** a provisioned key not yet bound to a chain (K7). It never signs.
- **BINDING without KEY:** a retired key whose rotation has not yet run (K5).
- **KEY alone:** an inconsistent record (K1).
- **Open:** a voter whose record is missing, lacks one of `Metadata`'s two copies, or holds neither KEY nor BINDING (which is how `Metadata` opens a lost or damaged copy) stops the node; only provisioning creates a record (network D2). Any other blob in the partition, a value with another length or layout, UNBOUND without KEY or with BINDING (checked before a missing record), `voted` other than 0 or 1, `voted = 0` with a non-zero epoch, a suite other than `0x0001`, or any other key is corruption, and the node stops (decision 0040).
- Proved by: `kestrel-signer` tests `open_refuses_missing_record`, `provision_refuses_existing_record`, `malformed_record_is_corrupt`, `open_refuses_stray_or_empty_blobs`, `open_refuses_a_lost_or_damaged_record`.
- **Writes:** every write of the record (K1 step 6, K3, K5, K6 step 3, K7, K8) syncs it twice, so both `Metadata` copies hold it and one damaged copy rolls nothing back. A stop between the two syncs followed by damage to the newer copy is part of F1 (decision 0040).
- Proved by: `kestrel-signer` test `every_write_survives_one_damaged_copy`.

### Journal partition name

`voter-<chain_id, 64 lowercase hex>-<epoch, decimal>`. This is unique per chain and epoch, as Commonware requires (CW `config.rs:208-212`).

### Context for authority signatures (SLH-DSA, FIPS 205 pure mode with context)

```
ctx = "KESTREL"            7 bytes ASCII
    ‖ layout       u8      = 0x01
    ‖ protocol_ver u16 BE  = 0x0001 on the testnet
    ‖ role_len     u8
    ‖ role         ASCII, role_len bytes
    ‖ chain_id     [u8; 32]
```

| Role | Signer | chain_id | ctx length |
| --- | --- | --- | --- |
| `authority-rotate` | Validator authority key | The chain the rotation applies to | 59 |

The crypto spec uses this layout for composite contexts or supersedes it in a decision record.

### Rotation authorization (signed offline by the authority key)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `format = 0x01` |
| 1 | 32 | `validator`: the validator's 32-byte account address hash (crypto spec, Addresses) |
| 33 | 8 | `rotation_seq: u64` BE; must equal the stored value + 1 |
| 41 | 2 | `key_suite: u16` BE |
| 43 | 2 | `key_len: u16` BE (1,344 for suite `0x0001`) |
| 45 | key_len | `new_key`: RFC 10073 §4 SerializePublicKey (ML-DSA-44 pk 1,312 ‖ Ed25519 pk 32) |

That is 1,389 bytes for suite `0x0001`. The authority signature is SLH-DSA-SHA2-128s over these bytes with `ctx(authority-rotate, chain_id)`: 7,856 bytes. A *signed rotation* is the authorization followed by its signature: 9,245 bytes for suite `0x0001`.

### Rotate-consensus-key transaction

- **Envelope:** an ordinary transaction (protocol spec) of type *rotate consensus key*. Any account may send and pay for it, normally the validator's fee key.
- **Payload:** one signed rotation.
- **Why it splits this way:** the offline step has no validity window; replay is stopped by `rotation_seq` (decision 0006).

### Ever-registered key set (execution state)

- **Entry:** `H = SHA-256("KESTREL-CONSENSUS-KEY" ‖ key_suite u16 BE ‖ key bytes)`, 32 bytes each.
- **Lifetime:** entries are never removed. The set is part of the canonical state root.

### Chain ID

Every chain's ID is the hash of its genesis, `chain_id = SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)`, including the first genesis and every testnet reset. The protocol spec owns the genesis format and keeps this derivation.

## Rules

### Journal guarantees (Commonware, as pinned)

**Safety property.** The validator never *releases* two conflicting votes (D4). Released means the vote has left the voter for the batcher, the reporter or the network.

J1. A locally built vote is appended to the journal, and that section is synced, before the vote reaches the batcher, the reporter or the network.
- **Signed but not journaled:** Commonware signs a vote before appending it. For example, notarize is signed at CW `state.rs:754` and appended at CW `actor.rs:685-692`. After a crash between the two, the signature is gone and was never sent, and the node may sign a different vote for that view. Only the journaled vote is ever released, so this is harmless.
- Each event-loop iteration appends to a single section and syncs it once before publishing (CW `voter/actor.rs:313-362`, `1415-1462`).
- `notify` asserts that the journal is synced (CW `actor.rs:974-987`).
- `publish_vote` requires a prior sync (CW `actor.rs:365-391`).
- The reporter sees local votes only after they are durable (CW `config.rs:191-193`).
- Proved by: `sim::signer::vote_never_leaves_before_sync` (crash injected at every sync); T16.

J2. On restart the voter replays the journal of its epoch partition and restores its own vote decisions, the certificates and the certification results (CW `actor.rs:1110-1181`, `state.rs:860-899`, `round.rs:806-859`).
- **Notarize and finalize:** a restored round does not sign them again (CW `round.rs:808-818`, `833-845`).
- **Nullify:** only the first nullify of a view is journaled; each retry re-signs it without appending (CW `actor.rs:603-616`), with identical bytes (D1).
- The batcher is not re-seeded with replayed votes. A cluster-wide stop recovers through timeouts (CW `actor.rs:1171-1179`).
- Proved by: `sim::signer::replay_restores_decisions`.

J3. Floor behaviour:
- the voter resumes from the highest finalization in its journal, or from the configured floor if that is higher;
- it skips replayed artifacts at or below the floor (CW `config.rs:89-95`, `actor.rs:1098-1131`);
- it journals and syncs the floor finalization when the journal holds none at or above it (CW `actor.rs:1190-1196`);
- it prunes sections below the retention window behind the last finalized view (CW `actor.rs:284-311`, `config.rs:248-250`).

It votes only where Commonware allows:
- finalize: only above the last finalized view (CW `state.rs:765-769`);
- nullify: only for the current view (CW `state.rs:550-552`);
- notarize: only for views its lookahead admits (CW `state.rs:723-728`).
- Proved by: `sim::signer::floor_only_moves_forward`.

J4. Failure handling on replay:
- **Stops the node:** a journal that cannot be opened or replayed, a complete entry that fails to decode (CW `actor.rs:1084`, `1114`, `1181`; `storage/src/journal/segmented/variable.rs:405-407`), a replayed vote from another signer, or a replayed nullify and finalize for the same view (CW `round.rs:809-844`).
- **Stops the node through Patch 4:** two own notarizes, or two own finalizes, for one view with different proposals. As pinned, Commonware ignores a second notarize proposal with a warning (CW `slot.rs:105-118`) and does not compare replayed finalizes (CW `round.rs:833-845`). The voter never writes such a pair (X1, X2), so the pair is corruption. Patch 4 (consensus spec) makes replay panic on it (decision 0010).
  - It compares own votes only. A replayed certificate for a different proposal is not a conflict.
  - It covers the views replay restores. Views at or below the replay floor are skipped (CW `actor.rs:1129-1131`). They are finalized and never signed again (J3).
- **Repaired by truncation:** a page that fails its checksum is treated as a torn write, and the section is cut at the last valid entry before it, even when later pages are valid (CW `variable.rs:405-407`, `660-737`; test `variable.rs:2311-2370`).
  - The failure is detected but cannot be told apart from a crash's torn write. Commonware's test helper documents that an in-flight sync can lose an interior page while later pages persist (CW `runtime/src/utils/buffer/paged/mod.rs:150-152`).
  - This repair is open finding F1.
- **Never lost by a torn rewrite:** the durable prefix of a partial page (CW `paged/mod.rs:30-49`).
- **How a voter panic stops the node:** Kestrel runs the runtime with `catch_panics` false (the default, CW `runtime/src/tokio/runtime.rs:183`). A task panic is then propagated to the runtime (CW `runtime/src/utils/handle.rs:559-620`).
- Proved by: `sim::signer::conflicting_journal_stops_node`, `sim::signer::undecodable_entry_stops_node`, `sim::signer::interior_page_truncated_documents_f1`; Patch 4 tests `replay_conflicting_own_notarize_panics` and `replay_conflicting_own_finalize_panics` (each pair in both orders), and `replay_own_notarize_with_other_certificate_ok`.

### What Kestrel adds to votes

D1. Every vote signature is deterministic: the same key and subject give the same bytes.
- **Why it matters:** a nullify retry re-signs every time, including after a restart (CW `state.rs:545-566`, `round.rs:578-585`), and Commonware requires deterministic schemes (CW `config.rs:158-160`).
- **What peers do otherwise:** a peer blocks a sender whose second vote has the same subject but different bytes, as "invalid signature" for notarize and finalize, or "conflicting nullify" (CW `batcher/round.rs:268-270`, `302-306`, `342-344`).
- A retry therefore produces bytes identical to the first attempt and to the journal entry.
- Proved by: vector `crypto/vectors/composite-deterministic.json` (the same key and message signed twice give identical bytes); `sim::signer::nullify_retry_identical_after_restart`.

D2. No signature leaves the process except a vote produced through the Simplex voter (J1) or a handshake signature (handshake spec). The Patch 2 scheme's `sign` is the only signing path for votes. Test-only signing helpers are `#[cfg(test)]` and absent from release builds.
- Proved by: `kestrel-signer` test `release_build_has_no_test_signer` (build check), plus review.

D3. There is no proposer signature. A leader commits to a proposal only through its notarize vote. Commonware relays a proposal before that vote is durable and may relay a different payload after a crash (CW `consensus/src/simplex/mod.rs:886-891`; `actor.rs:781-796`). Neither payload is signed, so a crash produces no slashable artifact (decision 0002).
- Proved by: `sim::signer::leader_crash_between_relay_and_sync_is_not_equivocation`.

D4. **Conflict table.** This is the single definition of equivocation, shared verbatim with the consensus spec. Two votes conflict only when the same consensus key signed both in one view slot (same chain, epoch and view), both verify after canonical decoding, and their (kind, subject) pair is in this table. The table judges released votes; a signature that never left the process is not a vote anyone can hold (J1).

| Kinds (kind bytes) | Conflict when | Commonware evidence |
| --- | --- | --- |
| notarize, notarize (0, 0) | The decoded proposals differ (parent or payload) | `ConflictingNotarize` (CW `batcher/round.rs:262-270`) |
| finalize, finalize (2, 2) | The decoded proposals differ | `ConflictingFinalize` (CW `batcher/round.rs:336-344`) |
| nullify, finalize (1, 2) | Always | `NullifyFinalize` (CW `batcher/round.rs:292-298`, `326-332`) |

**Never a conflict:**
- notarize and nullify for the same view (an honest timeout after voting);
- two votes with the same decoded subject but different bytes.

**Canonical decoding.** Subjects are compared as decoded values, and both votes must decode canonically, or they are rejected as invalid, not treated as evidence:
- non-canonical varints are rejected by Commonware's decoder (CW `codec/src/varint.rs:490-491`);
- **Ed25519:** each point (public key A and signature R) must be a canonical compressed encoding: y < p, and no sign bit when x = 0. This is checked by decompressing the point and re-compressing it, not by round-tripping a library's byte type, which only preserves the input. S must be < L. ZIP-215 verification in `ed25519-consensus` alone accepts non-canonical points.
- **ML-DSA:** the signature and public key must decode under FIPS 204 (`sigDecode`, including hint canonicality, and `pkDecode`) and re-encode to exactly the input.

Commonware's batcher already raises evidence by comparing proposals, not bytes (CW `batcher/round.rs:262-270`, `336-344`). Decision 0003.
- Proved by:
  - vectors `crypto/vectors/noncanonical-reject.json` and `consensus/vectors/conflict-table.json` (every row, both "never" cases, and the kind bytes);
  - `consensus` unit test `same_subject_two_encodings_not_evidence`.

### Cross-view exclusions (Commonware's, pinned by Kestrel tests)

X1. At most one notarize per (epoch, view), and no notarize after a nullify in that view (CW `round.rs:747-769`). Replay restores the "notarize sent" flag (CW `round.rs:808-818`). The exclusion covers journaled, and therefore releasable, notarizes. A notarize signed but not journaled before a crash was never released (J1).
- Proved by: `sim::signer::one_notarize_per_view_across_restart`.

X2. At most one finalize per (epoch, view), and none for a view at or below the last finalized view (CW `round.rs:774-802`, `state.rs:765-769`).
- Proved by: `sim::signer::one_finalize_per_view_across_restart`.

X3. Never nullify and finalize the same view:
- no nullify after a finalize (CW `round.rs:578-585`);
- no finalize after a nullify (CW `round.rs:778-780`);
- the same-term finalize gate (CW `state.rs:776-787`; `consensus/src/simplex/mod.rs:191-211`);
- replay rejects either order (CW `round.rs:819-844`).
- Proved by: `sim::signer::nullify_finalize_exclusive_across_restart`.

### Restart assumptions

A1. An ordinary restart trusts the journal and the signer record under exactly two assumptions:
- **one machine per key:** only one process, on one machine, ever holds a given consensus key;
- **storage keeps what it reports as flushed:** after `fdatasync` returns, the bytes survive power loss. Commonware uses this call on Linux (CW `runtime/src/storage/tokio/blob.rs:166-175`; directory sync `runtime/src/storage/mod.rs:78-95`).

Validators run on Linux, or on Windows under WSL2 with the data directory inside the WSL2 Linux filesystem (decision 0008). Under A1, a crash, a power cut, a WSL2 shutdown, or a whole-committee power loss followed by a simultaneous restart never produces a conflicting vote.
- Proved by: S5 tests T1, T4 and T6.

A2. The wizard's flush test refuses a data directory that fails any check below, on Linux and inside WSL2. The constants are testnet defaults that S5 tunes; operators cannot configure them.

| Check | Rule |
| --- | --- |
| Filesystem | ext4, xfs or btrfs (`statfs` magic). This excludes WSL2's `/mnt/c` (9p/drvfs) and network filesystems. |
| Flushes enabled | No `nobarrier` or `barrier=0` in `/proc/self/mountinfo` |
| Flush latency | 64 × (append 4 KiB, `fdatasync`) in the data directory; p99 ≤ 30 ms |
| Directory durability | Create, rename and directory `fsync` succeed |

Software cannot prove that a drive, or a WSL2 host's virtual disk, honours flushes. Storage that acknowledges a flush and then loses the data passes this test; that is AR1. S5 measures it by power-cut tests on representative Linux and Windows hosts.
- Proved by: `kestrel-node` wizard unit tests, one per check (fault-injected `statfs` and mountinfo fixtures); S5 T8.

### Signer record and key retirement

K0. Before the engine for epoch `e` starts, the handoff record that establishes `e`'s committee is durable in node storage. After a restart, the node's current epoch is the highest epoch whose handoff record is durable. A node therefore never starts an epoch's engine on handoff state it could lose.
- Proved by: `sim::signer::crash_between_handoff_and_engine_start`, `sim::signer::restart_resumes_durable_epoch` (from M3).

In M1 (one epoch), epoch 0's handoff record is the genesis body: its hash is the chain ID the store holds and checks at open (network D2). There is no separate record (decision 0040).
- Proved by (M1): `start_refuses_other_genesis` (network D2).

K1. Before starting the Simplex engine for epoch `e` on chain `c`, the node reads the signer record and applies, in order:
0. UNBOUND present: stop with "this key is not bound to a chain yet", keeping the key. Only step 6 starts the engine.
1. KEY absent and BINDING present: finish an interrupted retirement (K5), then exit with the retirement message.
2. KEY alone, with neither BINDING nor UNBOUND: retire (inconsistent record).
3. BINDING `chain_id ≠ c`: retire.
4. `voted = 1` and `last_voted_epoch > e`: retire (the journal or state is older than this key's last vote).
5. `voted = 1`, `last_voted_epoch = e`, and partition `voter-<c>-<e>` holds no blob: retire (missing journal).
6. Otherwise start. First, if partition `voter-<c>-<e>` holds a blob and BINDING has `voted = 0` or `last_voted_epoch < e`, write BINDING = (`c`, 1, `e`) (Writes): the journal may hold a durable vote whose K3 write never landed, which CW's replay does not report at or below its floor (decision 0046).

A record holding neither KEY nor BINDING never reaches K1: it stops the node at open (Signer record, Open).

Commonware opens an absent partition as an empty journal without error (CW `storage/src/journal/segmented/manager.rs:280-300`). This check is the only thing that tells a lost journal from a new one. K1 detects a journal that is missing or older than the signer record. It cannot detect the signer record and journal rolled back together (AR3).
- Proved by: `kestrel-signer` tests `unbound_record_never_starts`, `empty_record_never_votes`, `retire_on_key_without_binding`, `retire_on_chain_mismatch`, `retire_on_older_epoch`, `retire_on_missing_partition` (a partition never created, and one whose blobs were removed), `start_on_new_epoch`, `start_with_journal_present`, `start_with_no_vote_yet`, `unvoted_key_starts_at_a_later_epoch_without_journal`, `journal_with_older_binding_records_the_vote_at_start`, `crash_stop_and_lost_journal_never_restart_the_key`, `interrupted_retirement_resumes_on_start`, `retire_reason_follows_k1_order`, `other_chain_comes_before_missing_journal`; sim `m1_signer::journaled_vote_then_lost_journal_retires`, `k1_step6_interrupted_at_each_sync`.

K2. A journal that Commonware cannot replay (J4) stops the node. Because the failure persists, every restart stops again. The operator's path out is K6. If the operator deletes the partition instead, K1 step 5 retires the key.
- Proved by: `sim` `m1_signer::damaged_journal_stays_stopped`, then `retire_on_missing_partition`; `voter_panic_stops_the_node`.

K3. When the voter sends this node's first own vote of epoch `e` on the vote channel (after its journal sync), or replay reports one at start, and BINDING has `voted = 0` or `last_voted_epoch < e`, the node writes BINDING = (`c`, 1, `e`) to the record (Writes). It observes the vote through a transparent wrapper on the vote channel's sender and a latest-epoch cell, which never drop it and never delay voting (decision 0041). A crash before the write lands leaves BINDING older and the journal non-empty; the next start writes it (K1 step 6), since replay does not report votes at or below its floor.
- Proved by: unit tests `own_votes_seen_before_rate_limits` and `own_votes_wrapper_is_transparent` (`kestrel-node`); sim `binding_written_after_first_vote`, with a crash injected between the vote sync and the record's first sync; `kestrel-signer` tests `binding_written_once_per_epoch`, `binding_never_moves_back`, `older_epoch_vote_leaves_both_copies_unchanged`, `binding_crash_before_sync_still_starts`, `binding_at_epoch_transition_survives_each_stop`, `binding_survives_one_damaged_copy`, `record_vote_needs_a_voting_key`, `record_vote_needs_start_to_authorize`, `record_vote_refused_after_retired_or_replaced`. Only the key K1 authorized records votes.

K4. When finalized state records double-vote evidence (D4) against this node's current consensus key (staking spec, M3), the node retires the key. Before M3 there is no signal for a copy of the key voting elsewhere (AR2).
- Proved by: M3 test `retire_on_own_slashing_evidence`.

K5. Retiring a key does the following, in order:
1. remove KEY and any UNBOUND from the signer record, keeping BINDING, or writing BINDING = (`c`, 0, 0) if it is absent, and write the record (Writes). BINDING without KEY therefore always marks a retirement;
2. drop the in-memory key (the value removed from the record is zeroized as it is removed, before the write);
3. return to the caller.

**Callers.** On startup (K1, K2, K4), the node exits with a clear message naming the reason. `rotate-key` (K6) continues to generate the new key.
- **In M2:** `Consensus key retired (journal missing for epoch 41). This validator sits out until key rotation arrives in M3, or until a testnet reset.`
- **From M3:** `Consensus key retired (journal missing for epoch 41). Run kestrel validator rotate-key to register a new key with your authority key.`


A crash before step 1's first sync returns leaves the record as it was, or already retired if that sync's write reached the disk. In the first case K1's conditions and K4's evidence are durable, so retirement runs again, and an interrupted `rotate-key` is run again by the operator. A crash after that sync leaves BINDING without KEY in at least the newer copy, and the next start (K1 step 1) or `rotate-key` (K6 step 1) writes the record again. A retired key is never written back; there is no un-retire path.
- Proved by: `kestrel-signer` tests `retired_key_absent_from_both_copies`, `interrupted_retirement_resumes_on_start`, `interrupted_retirement_resumes_on_rotate_key`, `interrupted_retirement_completes_on_retire`, `retire_key_without_binding_leaves_marker`, `startup_exits_after_retirement`, `rotate_key_continues_after_retirement`.

K6. `kestrel validator rotate-key`:
1. if the record holds KEY, or BINDING without KEY, retires it (K5), which finishes an interrupted retirement;
2. generates a new key;
3. writes KEY and BINDING = (`c`, 0, 0) in one write (Writes);
4. only then writes the rotation authorization for the operator to sign offline.

The setup wizard takes the same path. It never reuses a consensus key, so a restored disk that goes through the wizard always gets a new key.
- Proved by: `kestrel-signer` tests of the record steps `rotate_key_never_reuses_existing_key`, `rotate_key_crash_before_record_sync`, `rotate_key_crash_after_first_sync`, `rotate_key_after_interrupted_retirement`, `rotate_key_from_unbound` (K5 removes UNBOUND with KEY), which become CLI tests when the command lands (decision 0040); wizard test `setup_never_reuses_existing_key`.

K7. **Provision.** On a partition holding no blob, the node draws a new key and writes KEY and UNBOUND in one write (Writes). It returns the public key and a handle on which alone K8 can run. No API imports a secret; the secret leaves the record only as the in-process signing key K1 step 6 gives the engine.
- Proved by: `kestrel-signer` tests `provision_exports_only_the_public_key`, `provision_refuses_existing_record`, `provision_crash_at_each_sync` (missing or empty, or unbound), `unbound_without_key_is_corrupt`, `unbound_with_binding_is_corrupt`, `provision_and_bind_survive_one_damaged_copy`.

K8. **Bind.** `bind(c)` exists only on K7's handle, in the process that provisioned (M1's `kestrel devnet init`), so a reopened record cannot be bound; c is the chain ID of the genesis that names the key (network D2). One write removes UNBOUND and writes BINDING = (`c`, 0, 0) (Writes).
- Proved by: `kestrel-signer` tests `bind_writes_binding_once`, `bind_crash_at_each_sync` (unbound or bound, never mixed), and the `compile_fail` doctest `reopened_record_cannot_bind`; network `interrupted_init_leaves_nothing`.

### Rotation

Rotation is built in M3. In M2 a retired validator sits out until M3 or a testnet reset.

R1. A signed rotation is valid against a state only if all of these hold:
- `validator` exists;
- `rotation_seq` equals the stored value + 1;
- the authority signature verifies under the validator's stored SLH-DSA public key with `ctx(authority-rotate, chain_id)`;
- `key_suite` is allowed;
- `new_key` is canonical and its Ed25519 half is neither weak nor small-order (crypto spec);
- `H(new_key)` is not in the ever-registered set.
- Proved by: execution vectors `rotation-valid.json` and `rotation-reject-*.json`, one per failed condition.

R2. The rotation transition:
- sets the validator's pending consensus key to `new_key`, replacing any earlier pending key;
- increments `rotation_seq`;
- adds `H(new_key)` to the ever-registered set immediately.

Registration also adds its key's hash. A key whose hash is in the set can never be registered or rotated to again.
- Proved by: `execution::rotation_burns_key_hash`, `execution::pending_rotation_replaced`.

R3. The pending key takes effect in the first committee frozen after the rotation's block, normally the next epoch (freeze point: staking spec). From that epoch, the old key is not a committee member, its votes count for nothing, and peers refuse it on the consensus channel. In the remaining views of the current epoch, the old key still holds its frozen weight. Its honest holder has retired it, so that weight is unavailable (H1).
- Proved by: `sim::signer::rotation_effective_next_epoch`, `sim::signer::old_key_votes_ignored_after_rotation`.

R4. Authority keys sign only rotation authorizations, under role `authority-rotate`. The consensus key signs only votes and the validator handshake; it never signs under an authority role, and the authority key never signs a vote.
- Proved by: crypto vector `context-separation.json` (each role's signature fails under every other role).

### Halt detection

H1. The node tracks *available weight*: the frozen weight of committee members whose votes it has verified (Commonware's `AttributableReporter`, CW `config.rs:184-190`) within the last 60 s of local time. The node is *halted* when no finalization has arrived for 60 s and available weight < Q. Both 60 s values are testnet defaults that S5 tunes.
- Proved by: `sim::signer::halt_reported_when_weight_below_quorum`, `…_not_reported_at_quorum`.

H2. `kestrel validator status` shows:
- the time since the last finalization;
- W, Q and the available weight;
- each committee member's last-seen age;
- while halted, a top line: `HALTED: available signing weight X of W; quorum needs Y more`.

Status output reads local time only and never affects consensus or execution.
- Proved by: CLI snapshot tests for the healthy and halted screens.

### Coordinated restart

Coordinated restart: specified in M4. Until then a halted testnet is reset with a fresh genesis and fresh keys (decision 0007).

## Failure handling

| Event | Result |
| --- | --- |
| Crash, power cut or WSL2 shutdown at any point, including between signing and journaling | Restart under J2, J3, K0 and K1; never releases two conflicting votes (A1) |
| Torn tail or torn interior page from an in-flight sync | Commonware truncates that section to its last valid entry (J4). Safe, because unsynced votes were never sent |
| Damage that is detected and not repaired (decode failure, conflicting own votes for one view above the replay floor, I/O error, both signer-record copies invalid; views at or below the floor are finalized and never voted again) | Node stops (J4, K2); persistent; rotation is the way back |
| A checksum failure in synced journal data, or in the newer signer-record copy | Detected but repaired as a torn write: open finding F1 |
| Signer record missing, lacking a copy, or empty (a lost or damaged record) | Node stops (Signer record, Open) |
| Journal missing, or signer record older or from another chain | Retire (K1) |
| Retirement interrupted | Completed on the next start or by `rotate-key` (K5) |
| Disk full | Commonware's sync fails and the voter panics (CW `actor.rs:356-360`); the node stops before publishing |
| Malformed rotation | Rejected deterministically (R1) |

## Security argument

**Assumptions:**
- A1;
- more than two-thirds of each epoch's frozen weight is honest;
- authority keys stay offline and uncompromised;
- the pinned Commonware code behaves as cited.

**Argument:**
- **Never releases two conflicting votes:**
  - every vote is durable before it is released (J1). A signature lost in a crash before journaling was never released;
  - restart restores every decision (J2) and never re-enters finalized views (J3), on durable epoch state (K0);
  - Commonware's exclusions (X1–X3) then forbid every pair in the conflict table (D4);
  - a retry re-creates identical bytes (D1), so it is never a second message.
- **Loss detection:**
  - a lost or older journal, or a record from another chain, shows up through BINDING, which records an epoch only after a durable vote (K3) or a journal for it that may hold one (K1 step 6, conservatively), so K1 sees it. A joint rollback of the record and journal does not (AR3);
  - corruption that is detected and not repaired, including conflicting own votes above the replay floor (Patch 4), stops the node and stays stopped (J4, K2);
  - a detected loss retires the key on this machine, even across a crash during retirement (K5).
- **Fencing:**
  - the retired key leaves the committee at the next freeze (R3) and can never return (R2);
  - a testnet reset changes the chain ID, so no old-chain signature counts on the new chain.
- **Evidence:**
  - D4 makes evidence a property of decoded messages, so neither encoding malleability nor deterministic retries can frame an honest validator.
- **What remains:** O1 stays open with F1 and AR1–AR5.

## Open finding

**F1:** damage to synced signing state that Commonware repairs as a torn write.
- **What happens:**
  - **Journal:** a checksum failure inside one section is detected, but Commonware cannot tell it from a crash's torn write, so it truncates the section instead of stopping (J4; CW `paged/mod.rs:150-152`, `variable.rs:2311-2370`).
  - **Signer record:** `Metadata` silently adopts the older copy when the newer one fails its checksum. With every write synced twice (Writes), this matters only after a stop between a write's two syncs followed by damage to the newer copy. The older copy then brings back the record before that write: a retired key, or an older BINDING (decision 0040).
- **Why it matters:** if the truncated entries held a sent vote in a still-active view, the node can sign a conflicting vote. A key retired by `rotate-key`, whose trigger is not durable, can vote again, and an older BINDING can hide a lost journal from K1.
- **Status:** this is an explicit, time-boxed exception to "corruption stops the node". It must be closed before M5, by an upstream Commonware fix that covers both the journal and `Metadata`'s silent fallback (issue draft in `docs/spec/consensus.md`), or by Kestrel's own (decision 0004).

## Accepted gaps

- **AR1:** storage that acknowledges a flush and later loses the data, including a WSL2 host that does not pass flushes to the drive. No software test detects it (design, Security model).
- **AR2:** a copy of the key voting on another machine has no local signal until M3 brings on-chain evidence (K4). Before that, A1 alone holds. Reassess with proof of possession before M5.
- **AR3:** a rollback that K1 cannot see, caused by restoring a backup, a filesystem or VM/WSL snapshot, or by AR1, after which the node is started without the wizard. Three cases:
  - the signer record and the journal are rolled back together, to any earlier point and in any epoch, with or without the handoff records;
  - the current epoch's journal alone is rolled back to an earlier, non-empty state within the epoch BINDING records;
  - a record restored to its unbound state after the key voted: it stops at K1 step 0, and K8 cannot bind it again.

  K1 compares the journal only with the signer record, and Kestrel keeps no durable record outside the data directory, so the restored pair looks consistent. This breaks A1. The hard rule "a restored or copied consensus key is retired" is enforced by the wizard, which always makes a new key, not by detection. The guides say to restore a validator only through the wizard and never to snapshot-roll-back its data directory (decision 0005).
- **AR4:** the journal is deleted or lost after the first durable vote of an epoch and before BINDING records it, at K3's write or, after a stop inside that window, at the next start (K1 step 6). K1 then sees an older BINDING and starts with an empty journal. The window is one `Metadata` sync once per epoch, plus the time until the next start if the node stops inside it; it no longer extends past that start (decision 0046).
- **AR5:** the deterministic ML-DSA variant gives up fresh signing randomness, which FIPS 204 §3.4 says helps against side channels, especially fault attacks. Home validators are not exposed to physical fault injection by others (decision 0003).

## Test plan

**Shared harness.** T1, T4, T5, T10, T13, T14 and T16 run in `sim/` under Commonware's deterministic runtime with storage fault injection (`FaultConfig`, as used at CW `storage/src/journal/segmented/variable.rs:1959`). T2, T3, T6, T8 and T13 run as S5 drills on real home PCs, on Linux and on Windows under WSL2. T12 and T15 are unit tests and vectors. T7 (restart drill) and T11 (successor adoption) move to M4 with coordinated restart. Each drill is scripted, and its pass bar has two parts:
- no two conflicting released votes, checked with the D4 conflict table over every node's journal and all observed votes;
- no finalize vote for a block before that block is executed, validated and durably stored (hard rule "Finalizing").
  - It is checked from one ordered event trace per node: the node records `block_durable(height, digest)` after the block store's sync returns, and `finalize_sent(view, digest)` when a finalize leaves the voter, into the same in-process ordered log.
  - In `sim/` the deterministic runtime gives the order directly.
  - File timestamps are not used.

Unit tests and vectors are named under each rule.

### S5 part 1, before M1 (decision 0032)

Before M1 the only flush points are the vote journal's sync (H5's `journal-sync-before` and `journal-sync-after`) and the simulation block store's (`block-write-before`, `block-write-after` and `block-sync-after`). In M1 the signer record's two syncs of K3 and K5 join them (decision 0051). K7's and K8's run only in provisioning, whose interruption is discarded (K8), and K6 has no M1 caller; their crash cuts are unit tests (decision 0054); the handoff sync (K0) joins in M3.

P1. **T1 by power loss.** At each flush point, one member halts and, within 1 ms, loses power alone while the others run on. Halted before a sync, it loses what the sync would have made durable, or keeps a proper prefix or a subset of its bytes, checked byte for byte. For the journal, that is the net difference between the durable and the completed-sync images; for the block store, it is the block, after its write. Halted after a sync, it keeps what the sync made durable. The torn journal replays the same entries as the durable image, the completed-sync image's replay strictly extends that replay, and the replay holds every vote the member sent. The pass bar is the harness's two parts across the loss, with B3 judged against the blocks that survived. Finality resumes, and every member finalizes a view at least 100 numbers past the latest vote when the member rejoins; skipped views count.
- Proved by: `sim` `s5_power_loss_at_every_flush_point`; the record's syncs, on the real node: `s5_power_loss_at_record_flush_points` (the record comes back as before or after the write).

P2. **T4.** The whole committee loses power at a random moment, through the deterministic runtime's crash, with each of its retention policies. Whether a write is in flight depends on the moment, so only P1 guarantees a tear. It restarts all together (no added stagger, though each start waits for its network registration), or one by one in random order over up to 10 s. The pass bar is P1's. Each member's time from its start to its first vote past its latest sent or journaled view is reported against the design's 10 s.
- Proved by: `sim` `s5_whole_committee_power_loss`.

P3. **A2's flush latency on Linux.** A2's latency subcheck (64 × (append 4 KiB, sync)) is run 20 times on the filesystem `TMPDIR` names. Each run's p99 is reported against 30 ms. Hosts under WSL2 and the friends' machines come with the rest of S5.
- Measured by: `sim` `measure::flush::measure_flush_latency` (ignored; run by hand).

| Test | What it does | Rules proved |
| --- | --- | --- |
| T1 Crash at every flush point | For every sync in the voter loop, the signer-record syncs (K3, K5, K6) and the handoff sync (K0): crash before, during (torn) and after. Restart and continue for 100 views. | J1–J4, D1, X1–X3, K0, K3, K5, K6, A1 |
| T2 Restore from backup | Back up a running validator's data directory, run on, then restore it: (a) through the wizard; (b) started directly in a later epoch; (c) started directly in the same epoch. | K6 (a: a new key, the old one never signs); AR3 documented (b, c: not detected) |
| T3 Two machines, one key | Copy the signer record and journal to a second machine and start both. Before M3, record the conflicting votes and check that peers block the equivocator; from M3, expect K4 retirement. | D4, K4, AR2 |
| T4 Whole-committee power loss | Cut power to all validators within 100 ms; restart together and in random order. | J2, J3, D1, K0, A1 |
| T5 Filesystem rollback | Roll back (a) the journal only, (b) the signer record only, (c) both, to snapshots in the same epoch and in an earlier epoch, with and without the handoff records. | K1: a to an earlier epoch or to an empty partition (step 5 retires); b in either epoch (safe start, the journal is intact), or to its unbound state (step 0 stops). AR3 documented: a within the same epoch to a non-empty prefix; c in every case (not detected). |
| T6 Windows host under WSL2 | Host sleep mid-view, then wake after 10 s, 10 min and across an epoch boundary; `wsl --shutdown` mid-view; host power cut. | J2, A1, K0, K1; voter clock-jump rule (design) |
| T8 Flush test | Each A2 check fails one at a time, on Linux and in WSL2 (including a data directory under `/mnt/c`). | A2 |
| T9 Rotation | A valid rotation, every R1 rejection, a second rotation replacing a pending one, a key reused after retirement. | R1–R4 |
| T10 Epoch boundary | Crash between the durable handoff and engine start, and between engine start and the first vote, at an epoch boundary. | K0, K1, K3 |
| T12 Journal page damage | Corrupt an interior page of a synced section. Expect truncation: this documents F1 until it is fixed, and then flips to expect a stop. | J4, F1 |
| T13 Committee power cuts at transitions | Cut power to the whole committee at each of: just after a handoff sync; just before and just after the first vote of an epoch; and between that vote and its BINDING sync. On restart, every healthy key must survive (no false retirement). | K0, K1, K3 |
| T14 Storage failures | (a) Crash before, between and after both retirement syncs (K5), for a record with and without BINDING; then either start, or run `rotate-key` directly before any start. (b) A non-empty same-epoch journal rollback and a joint rollback (both document AR3). (c) Journals holding a nullify and a finalize for one view, two different own notarizes, and two different own finalizes, each pair in both orders, in views above the replay floor (stop); and an own notarize with a certificate for another proposal (no stop). (d) Disk full during a journal sync and during a signer-record sync. | K5, K6, J4, Patch 4, AR3, failure table |
| T15 Evidence and chain separation | Votes with alternate encodings of one subject (never evidence, and rejected if non-canonical). A nullify and a finalize for one view (evidence). Two notarizes for different proposals (evidence). Votes and transactions from a chain with another ID (rejected). | D1, D4 |
| T16 Crash at the signing boundary | For each vote kind, as leader and as non-leader, crash after the signature is computed and before the journal append (notarize: between CW `state.rs:754` and `actor.rs:685-692`). On restart the node may sign a different vote for that view. Check that only journaled votes are ever released and that no two released votes conflict. | J1, D4, X1–X3 |

## Notes for other specs

- **Crypto:**
  - votes use deterministic ML-DSA (D1);
  - verifiers enforce canonical encodings of both halves and of public keys (D4);
  - composite contexts adopt the context layout above;
  - the suite registry assigns `0x0001`;
  - offline keys are standalone SLH-DSA.
- **Consensus:** the D4 conflict table verbatim, including the kind bytes and canonical decoding; no proposer signature (D3); Patch 4, stop on conflicting own votes at replay (J4).
- **Protocol:**
  - every chain's ID is the hash of its genesis, including testnet resets and the first genesis;
  - the rotate-consensus-key payload;
  - `validator` is the 32-byte account hash.
- **Execution and staking:**
  - the ever-registered set;
  - `rotation_seq`;
  - the pending key;
  - the freeze point and the durable handoff record (K0);
  - double-vote evidence per D4.

## Open questions

1. Is Commonware's tokio storage on Windows needed for native validators? It does not build there today (decision 0008); upstream issue drafted.

Resolved by the owner on 2026-12-08:
- the chain ID is the genesis hash for every chain;
- `validator` is the 24-byte account hash (32 bytes since the owner's address decision of 2026-12-09);
- 60 s and 30 ms are testnet defaults that S5 tunes;
- on retirement at startup the node exits with a message: sit out until M3 or a testnet reset in M2, and `kestrel validator rotate-key` from M3;
- Windows validators run under WSL2;
- offline keys are standalone SLH-DSA.

## Changelog

- 2026-12-08: first draft, then three rounds of Codex review (`prompts/reviews/signer-spec-codex-findings.md`). Owner decisions along the way: decisions 0002–0010, F1 as a time-boxed open finding, Windows validators under WSL2, Patch 4, AR3 widened to joint rollback.
- 2026-12-08: scope cut. Coordinated restart moved to M4 (decision 0007), with its report and genesis formats, the `authority-restart-report` and `release-genesis` roles, adoption and tests T7 and T11. Device detection dropped from the flush test, which times syncs on the data directory itself.
- 2026-12-08: Codex round 3 passed under the merge rule (no released conflicting vote). The safety property is stated as never releasing two conflicting votes, with a signing-boundary test (T16). The conflict stop is qualified to views above the replay floor. K5 returns to its caller, with an M2 sit-out message.
- 2026-12-08: the signed subject's payload corrected to the 100-byte coding commitment (Codex round 1 on the wallet-trust spec). No rule changed.
- 2026-12-09: `validator` and the rotation authorization's account hash grow to 32 bytes (owner's address decision, crypto spec and decision 0021); the authorization is 1,389 bytes and a signed rotation 9,245.
- 2026-12-12: S5 part 1, before M1 (decision 0032): P1 runs T1 by one member's power loss at every flush point that exists before M1, P2 runs T4, and P3 measures A2's flush latency on the development host. No rule changed.
- 2026-12-14 (owner, 6c Codex round 1): K1 step 6 writes BINDING at start when the epoch's journal holds a blob and BINDING is older. CW's voter does not replay-report own votes at or below its floor, so K3's replay path missed them (decision 0046). AR4 ends at the next start. Writes lists K1 step 6; O1's loss detection says BINDING may also record a journaled epoch.
- 2026-12-14 (M1 PR 6g): the signer record's syncs (K3, K5, K6) join P1's flush points; K1, K2 and P1 name their sim proofs (decision 0051). No rule changed.
- 2026-12-15 (M1 PR 9a; owner, decision 0054 D-1): provisioning before genesis. The record gains UNBOUND (K7), and K8 binds the chain ID in one later write. K1 step 0 stops an unbound key. Provisioning no longer uses K6, so K6 leaves P1's sim cases. The sim provisions and binds as init does; its queued draw stays only so K7 draws each member's seed key (decision 0054). K5 removes UNBOUND with KEY; AR3 covers an unbound record restored and bound again.
- 2026-12-15 (owner, on #107): K7 and K8 approved for M1, where devnet init provisions and binds in one process. Open for M2: provisioning on a validator's own machine with a bind in a later process, to be designed with O1 (Scope, Not built).
