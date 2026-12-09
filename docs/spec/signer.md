# Spec: signer

Status: draft (revised after Codex review)
Owner approval: pending

## Purpose

The signer decides when a validator may sign a consensus vote and what it keeps so that it never signs two conflicting votes. Kestrel keeps the safety work in Commonware Simplex's own vote journal and adds only what Commonware lacks:
- deterministic signatures, so a retry is byte-identical;
- a small signer record that detects a missing or older journal;
- permanent key retirement;
- key rotation through the offline authority key;
- halt detection;
- a coordinated restart when too little signing weight remains.

This narrows risk O1 (cloned or rolled-back signing state can double-sign) but does not close it. O1 stays open with open finding F1 and the accepted gaps AR1–AR5.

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
- coordinated restart by state export;
- the S5 test plan.

**Does not cover (owned elsewhere):**
- the composite signature context layout for votes, suite registry and canonical encodings (crypto spec);
- Patch 2's certificate format (consensus spec);
- the transaction envelope and the general genesis format (protocol spec);
- the committee freeze point, the handoff record and slashing evidence (staking and handoff spec, M3);
- release-key formats other than the restart genesis (wallet-trust spec).

**Not built:**
- same-chain disaster recovery;
- proposer signatures (decision 0002);
- a Kestrel journal fix (F1 stays open until closed, decision 0004);
- machine binding of keys (decision 0005);
- native Windows validators (decision 0008).

## Definitions

- **CW `path:line`**: a location in `commonwarexyz/monorepo` at `2a4fd93` (tag v2026.11.0). Voter paths are under `consensus/src/simplex/actors/voter/`; batcher paths under `consensus/src/simplex/actors/batcher/`.
- **Vote**: a Simplex `notarize(proposal)`, `nullify(round)` or `finalize(proposal)` signed by this validator's consensus key.
- **Vote kind byte**: Commonware's `Vote` wire tag: `0` notarize, `1` nullify, `2` finalize (CW `consensus/src/simplex/types.rs:227-242`).
- **View slot**: (chain ID, epoch, view). Two votes by one key conflict only if they are in the same view slot and their (kind, decoded subject) pair is a row of the D4 table.
- **Journal**: Simplex's write-ahead log, one Commonware segmented journal per epoch partition. The voter appends each artifact to the section numbered by its view (CW `voter/actor.rs:321-336`, `config.rs:208-212`).
- **Signer record**: the Commonware `Metadata` partition `signer` that holds the consensus key and its binding (format below).
- **Consensus key**: the validator's hot RFC 10073 MLDSA44-Ed25519 key, used for votes and the validator handshake.
- **Authority key**: the validator's offline standalone SLH-DSA-SHA2-128s key, from its own mnemonic. It signs rotation authorizations and restart reports only.
- **Release key**: the owner's offline standalone SLH-DSA key (trust anchor). It signs the restart genesis.
- **Handoff record**: the durable record that establishes an epoch's frozen committee (staking and handoff spec).
- **W, Q**: an epoch's total frozen weight, and the quorum ⌊2W/3⌋ + 1.
- **Retire**: permanently stop a consensus key from signing on this machine and require a new key through rotation.

## State and formats

### Vote bytes (Commonware's encoding; Kestrel adds deterministic signing)

- **Signed subject** (CW `types.rs:197-205`):
  - notarize and finalize sign a `Proposal` = `Round` ‖ parent `View` ‖ payload digest (CW `types.rs:732-738`);
  - nullify signs a `Round`;
  - `Round` = epoch ‖ view (CW `consensus/src/types.rs:849-854`);
  - epoch and view are `UInt` varints (CW `consensus/src/types.rs:132-136`, `473-477`), and the decoder rejects non-canonical varints (CW `codec/src/varint.rs:490-491`);
  - the payload is the 32-byte SHA-256 block digest.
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
| 1 | KEY | `suite: u16` ‖ `len: u16` ‖ `secret: [u8; len]`. For suite `0x0001` (MLDSA44-Ed25519-SHA512, provisional until the crypto registry), `len = 64` and `secret` = RFC 10073 §4 SerializePrivateKey (ML-DSA seed 32 ‖ Ed25519 private key 32). | K6, together with BINDING |
| 2 | BINDING | `chain_id: [u8; 32]` ‖ `voted: u8` (0 = no vote yet, 1 = voted) ‖ `last_voted_epoch: u64` (0 when `voted = 0`) | K6 (`voted = 0`), K3 (`voted = 1`), C6 (successor adoption, `voted = 0`) |

No other keys exist.
- **Empty record:** a node that does not vote.
- **KEY with BINDING:** a voting key.
- **BINDING without KEY:** a retired key whose rotation has not yet run (K5).
- **KEY without BINDING:** an inconsistent record (K1).

### Journal partition name

`voter-<chain_id, 64 lowercase hex>-<epoch, decimal>`. This is unique per chain and epoch, as Commonware requires (CW `config.rs:208-212`).

### Context for authority and release signatures (SLH-DSA, FIPS 205 pure mode with context)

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
| `authority-restart-report` | Validator authority key | The chain being restarted | 67 |
| `release-genesis` | Release key | The chain being restarted | 58 |

The crypto spec uses this layout for composite contexts or supersedes it in a decision record.

### Rotation authorization (signed offline by the authority key)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 1 | `format = 0x01` |
| 1 | 24 | `validator`: the validator's 24-byte account address hash |
| 25 | 8 | `rotation_seq: u64` BE; must equal the stored value + 1 |
| 33 | 2 | `key_suite: u16` BE |
| 35 | 2 | `key_len: u16` BE (1,344 for suite `0x0001`) |
| 37 | key_len | `new_key`: RFC 10073 §4 SerializePublicKey (ML-DSA-44 pk 1,312 ‖ Ed25519 pk 32) |

That is 1,381 bytes for suite `0x0001`. The authority signature is SLH-DSA-SHA2-128s over these bytes with `ctx(authority-rotate, chain_id)`: 7,856 bytes. A *signed rotation* is the authorization followed by its signature: 9,237 bytes for suite `0x0001`.

### Rotate-consensus-key transaction

- **Envelope:** an ordinary transaction (protocol spec) of type *rotate consensus key*. Any account may send and pay for it, normally the validator's fee key.
- **Payload:** one signed rotation.
- **Why it splits this way:** the offline step has no validity window; replay is stopped by `rotation_seq` (decision 0006).

### Ever-registered key set (execution state)

- **Entry:** `H = SHA-256("KESTREL-CONSENSUS-KEY" ‖ key_suite u16 BE ‖ key bytes)`, 32 bytes each.
- **Lifetime:** entries are never removed. The set is part of the canonical state root and is carried by a restart export.

### Restart report (written by `kestrel validator restart-report`)

| Field | Size |
| --- | --- |
| `format = 0x01` | 1 |
| `validator` | 24 |
| `declaration_id`: the ID of the restart declaration this report answers (C1) | 32 |
| `cert_len: u32` BE | 4 |
| Highest finality certificate held ‖ the header it certifies (protocol spec encodings) | cert_len |
| `handoff_len: u32` BE | 4 |
| Handoff records needed to verify the certificate beyond the owner's verified handoff chain: at most 8 records, each within the handoff spec's size limit (normally none) | handoff_len |
| `has_rotation: u8` (0 or 1) | 1 |
| Signed rotation, present only when `has_rotation = 1` (the key is retired) | 0 or 9,237 |
| `report_signature`: SLH-DSA-SHA2-128s by the validator's authority key over every byte above, with `ctx(authority-restart-report, old chain_id)` | 7,856 |

A report is at most 1 MiB (1,048,576 bytes). A larger file is rejected before parsing.

### Restart genesis body (signed by the release key)

| Field | Size |
| --- | --- |
| `format = 0x01` | 1 |
| `previous_chain_id` | 32 |
| `export_height` | 8 BE |
| `export_block_hash` | 32 |
| `export_state_root` | 32 |
| `snapshot_hash`: SHA-256 of the canonical state snapshot | 32 |
| `rotation_count` | 2 BE |
| `rotations`: signed rotations, sorted by `validator` | 9,237 each for suite `0x0001` |

- **Chain ID:** every chain's ID is the hash of its genesis, `chain_id = SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)`. A restart genesis contains `previous_chain_id`, so its ID always differs from the old one. The protocol spec owns the general genesis format and keeps this derivation.
- **Release signature:** SLH-DSA-SHA2-128s over `genesis_body` with `ctx(release-genesis, previous_chain_id)`.

## Rules

### Journal guarantees (Commonware, as pinned)

J1. A locally built vote is appended to the journal, and that section is synced, before the vote reaches the batcher, the reporter or the network.
- Each event-loop iteration appends to a single section and syncs it once before publishing (CW `voter/actor.rs:313-362`, `1415-1462`).
- `notify` asserts that the journal is synced (CW `actor.rs:974-987`).
- `publish_vote` requires a prior sync (CW `actor.rs:365-391`).
- The reporter sees local votes only after they are durable (CW `config.rs:191-193`).
- Proved by: `sim::signer::vote_never_leaves_before_sync` (crash injected at every sync).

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

D4. **Conflict table.** This is the single definition of equivocation, shared verbatim with the consensus spec. Two votes conflict only when the same consensus key signed both in one view slot (same chain, epoch and view), both verify after canonical decoding, and their (kind, subject) pair is in this table.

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

X1. At most one notarize per (epoch, view), and no notarize after a nullify in that view (CW `round.rs:747-769`). Replay restores the "notarize sent" flag (CW `round.rs:808-818`).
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
| Local device | Not network, FUSE, tmpfs or overlay; not USB-attached (`/sys/block/<dev>` transport). Inside WSL2 this sees only the guest's virtual disk, not where Windows stores it; the guide covers the host side. |
| Flushes enabled | No `nobarrier` or `barrier=0` in `/proc/self/mountinfo` |
| Flush latency | 64 × (append 4 KiB, `fdatasync`) in the data directory; p99 ≤ 30 ms |
| Directory durability | Create, rename and directory `fsync` succeed |

Software cannot prove that a drive, or a WSL2 host's virtual disk, honours flushes. Storage that acknowledges a flush and then loses the data passes this test; that is AR1. S5 measures it by power-cut tests on representative Linux and Windows hosts.
- Proved by: `kestrel-node` wizard unit tests, one per check (fault-injected `statfs`, mountinfo and sysfs fixtures); S5 T8.

### Signer record and key retirement

K0. Before the engine for epoch `e` starts, the handoff record that establishes `e`'s committee is durable in node storage. After a restart, the node's current epoch is the highest epoch whose handoff record is durable. A node therefore never starts an epoch's engine on handoff state it could lose.
- Proved by: `sim::signer::crash_between_handoff_and_engine_start`, `sim::signer::restart_resumes_durable_epoch`.

K1. Before starting the Simplex engine for epoch `e` on chain `c`, the node reads the signer record and applies, in order:
1. KEY and BINDING both absent: run without voting.
2. KEY absent and BINDING present: finish an interrupted retirement (K5), then exit with the retirement message.
3. KEY present and BINDING absent: retire (inconsistent record).
4. BINDING `chain_id ≠ c`:
   - if the node holds a durable adopted restart genesis (C6) whose `previous_chain_id` is `c` and whose chain ID is BINDING's: refuse to start on the replaced chain and exit, without retiring (old-chain refusal);
   - otherwise retire.
5. `voted = 1` and `last_voted_epoch > e`: retire (the journal or state is older than this key's last vote).
6. `voted = 1`, `last_voted_epoch = e`, and partition `voter-<c>-<e>` holds no blob: retire (missing journal).
7. Otherwise start.

Commonware opens an absent partition as an empty journal without error (CW `storage/src/journal/segmented/manager.rs:280-300`). This check is the only thing that tells a lost journal from a new one. K1 detects a journal that is missing or older than the signer record. It cannot detect the signer record and journal rolled back together (AR3).
- Proved by: `kestrel-signer` tests `no_record_runs_without_voting`, `retire_on_key_without_binding`, `retire_on_chain_mismatch`, `refuse_replaced_chain_without_retiring`, `retire_on_older_epoch`, `retire_on_missing_partition`, `start_on_new_epoch`, `start_with_no_vote_yet`.

K2. A journal that Commonware cannot replay (J4) stops the node. Because the failure persists, every restart stops again. The operator's path out is K6. If the operator deletes the partition instead, K1 step 6 retires the key.
- Proved by: `sim::signer::damaged_journal_stays_stopped`, then `retire_on_missing_partition`.

K3. When the reporter delivers this node's first own vote of epoch `e` (after it is durable, CW `config.rs:191-193`) and BINDING has `voted = 0` or `last_voted_epoch < e`, the node writes BINDING = (`c`, 1, `e`) and syncs the record. This write never delays voting. A crash before it lands leaves BINDING older and the journal non-empty, which K1 accepts (see AR4).
- Proved by: `sim::signer::binding_written_after_first_vote`, with a crash injected between the vote sync and the record sync.

K4. When finalized state records double-vote evidence (D4) against this node's current consensus key (staking spec, M3), the node retires the key. Before M3 there is no signal for a copy of the key voting elsewhere (AR2).
- Proved by: M3 test `retire_on_own_slashing_evidence`.

K5. Retiring a key does the following, in order:
1. remove KEY from the signer record, keeping BINDING, or writing BINDING = (`c`, 0, 0) if it is absent, and sync. BINDING without KEY therefore always marks a retirement;
2. sync again, so the older `Metadata` copy is also rewritten without KEY (CW `storage.rs:358-362`);
3. drop the in-memory key;
4. exit with a clear message naming the reason and the command, for example: `Consensus key retired (journal missing for epoch 41). Run kestrel validator rotate-key to register a new key with your authority key.`

A crash after step 1 leaves BINDING without KEY, and the next start (K1 step 2) or `rotate-key` (K6 step 1) repeats step 2. A crash before step 1 leaves the trigger in place (K1's conditions and K4's evidence are durable), so retirement runs again. A retired key is never written back; there is no un-retire path.
- Proved by: `kestrel-signer` tests `retired_key_absent_from_both_copies`, `interrupted_retirement_resumes_on_start`, `interrupted_retirement_resumes_on_rotate_key`, `retire_key_without_binding_leaves_marker`.

K6. `kestrel validator rotate-key`:
1. if the record holds KEY, retires it (K5); if it holds BINDING without KEY, finishes K5 step 2 first;
2. generates a new key;
3. writes KEY and BINDING = (`c`, 0, 0) in one sync;
4. only then writes the rotation authorization for the operator to sign offline.

The setup wizard takes the same path. It never reuses a consensus key, so a restored disk that goes through the wizard always gets a new key.
- Proved by: CLI tests `rotate_key_never_reuses_existing_key`, `setup_never_reuses_existing_key`, `rotate_key_crash_before_record_sync`, `rotate_key_after_interrupted_retirement`.

### Rotation

R1. A signed rotation is valid against a state only if all of these hold:
- `validator` exists;
- `rotation_seq` equals the stored value + 1;
- the authority signature verifies under the validator's stored SLH-DSA public key with `ctx(authority-rotate, chain_id)`;
- `key_suite` is allowed;
- `new_key` is canonical and its Ed25519 half is neither weak nor small-order (crypto spec);
- `H(new_key)` is not in the ever-registered set.
- Proved by: execution vectors `rotation-valid.json` and `rotation-reject-*.json`, one per failed condition.

R2. The rotation transition, used both by the transaction and by a restart genesis (C4):
- sets the validator's pending consensus key to `new_key`, replacing any earlier pending key;
- increments `rotation_seq`;
- adds `H(new_key)` to the ever-registered set immediately.

Registration also adds its key's hash. A key whose hash is in the set can never be registered or rotated to again.
- Proved by: `execution::rotation_burns_key_hash`, `execution::pending_rotation_replaced`.

R3. The pending key takes effect in the first committee frozen after the rotation's block, normally the next epoch (freeze point: staking spec). From that epoch, the old key is not a committee member, its votes count for nothing, and peers refuse it on the consensus channel. In the remaining views of the current epoch, the old key still holds its frozen weight. Its honest holder has retired it, so that weight is unavailable (H1).
- Proved by: `sim::signer::rotation_effective_next_epoch`, `sim::signer::old_key_votes_ignored_after_rotation`.

R4. Authority keys sign only rotation authorizations and restart reports, under roles `authority-rotate` and `authority-restart-report`. The consensus key never signs under an authority or release role, and the authority key never signs a vote.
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

C1. **Trigger.** The owner declares a coordinated restart when the chain is halted (H1) and the missing weight cannot return, for example because retired keys cannot be replaced while the epoch handoff itself needs Q. The declaration names the old chain ID and a report deadline 48 h later (a testnet default).
- **Declaration bytes:** `format = 0x01` ‖ old `chain_id` (32) ‖ deadline (Unix seconds, u64 BE) ‖ `attempt` (u32 BE, 0 for the first declaration on this chain).
- **Declaration ID:** `SHA-256("KESTREL-RESTART-DECLARATION" ‖ declaration bytes)`. The owner publishes the declaration bytes; `restart-report` reads them and puts the ID in the report.
- Proved by: restart drill T7, `restart::declaration_id_vector`.

C2. **Reports.** Each operator stops the old node and runs `kestrel validator restart-report`.
- An operator whose key is retired first runs `kestrel validator rotate-key` (K6), and the report includes that signed rotation, with `rotation_seq` = stored + 1 under the old chain ID.
- Healthy keys carry over and include no rotation.
- Every report is signed offline by the validator's authority key.
- The owner checks a report in this order and accepts it only if every check passes. The cheap checks come first, and the expensive ones are bounded: one report signature, at most one rotation signature, one certificate and at most 8 handoff records.
  - it is at most 1 MiB, checked before parsing;
  - it parses, and it holds at most 8 handoff records;
  - its `declaration_id` is the current declaration's;
  - its signature verifies under the authority key that `validator` has in the owner's verified state of the old chain;
  - its certificate verifies against the committee of its epoch. That committee is reached from the release-pinned checkpoint through the owner's own verified handoff chain, extended only by the report's handoff records, each checked in order, stopping at the first failure;
  - any rotation in it is valid under R1.
- **The reporter is authenticated by the report signature, not by the certificate.** Only members of the halted epoch's frozen committee count toward quorum, each at its frozen weight and only once.
- **Several reports from one validator:**
  - the owner keeps the highest verified certificate among them, whatever the arrival order;
  - if they carry two or more different rotations, none is applied. That validator rotates on the new chain after it resumes (R1).
- Proved by: `restart::report_roundtrip`, `restart::report_rejects_unsigned_or_wrong_role`, `restart::report_rejects_oversize_before_parse`, `restart::report_counted_once_per_validator`, `restart::report_rejects_non_member_for_quorum`, `restart::report_rejects_too_many_handoffs`, `restart::report_handoff_chain_anchored_at_checkpoint`, `restart::report_rejects_other_declaration`, `restart::report_keeps_highest_certificate_any_order`, `restart::report_conflicting_rotations_none_applied`, `restart::report_caps_checked_before_signature`.

C3. **Export point.** Collection ends when every operator has reported or the deadline passes, whichever is first, but never before accepted reports from validators holding ≥ Q of the halted epoch's weight are in. The export point is the highest finality certificate among the accepted reports.
- Proved by: `restart::export_point_is_highest_valid_certificate`, `restart::waits_for_quorum_of_reports`.

C4. **Export.** The owner exports the canonical state at the export block and checks its root against `export_state_root`. Then:
- balances, stake, accounts, nonces, keys, `rotation_seq` and the ever-registered set carry over as exported;
- at most one rotation per validator is included, and a rotation that fails R1 is left out;
- the rotations are then applied one after another in ascending `validator` order, each through R1/R2 against the state left by the previous one. Each application updates `rotation_seq`, the pending key and the ever-registered set, so two rotations naming the same new key cannot both apply;
- every validator without a rotation keeps its key;
- the genesis is a freeze point, so pending keys take effect in the epoch-0 committee, which the normal staking rules compute.
- Proved by: `restart::export_reproducible` (two exports of the same block give identical bytes), `restart::rotations_use_r1_r2`, `restart::duplicate_new_key_across_rotations_rejected`, `restart::two_rotations_one_validator_rejected`, `restart::retired_keys_replaced_others_carried`.

C5. **Release.** The owner signs the genesis body with the release key (`ctx(release-genesis, previous_chain_id)`) and ships it, with the snapshot hash, as a signed release. A node accepts the new chain only if:
- the release signature verifies;
- `chain_id` equals the genesis hash;
- the snapshot hashes to `snapshot_hash`, and its root equals `export_state_root`;
- **predecessor linkage:** `previous_chain_id` is the chain the node was on, and if the node holds the block at `export_height`, its hash equals `export_block_hash`;
- the node itself re-applies the rotations exactly as in C4, in ascending `validator` order, and rejects the genesis if `rotations` is not sorted, names a validator twice, or contains a rotation that fails R1;
- the node computes the epoch-0 committee itself.

If the node holds a finalized block above `export_height`, it warns the operator before adopting, as C7 does for wallets.
- Proved by: `restart::genesis_rejects_*` vectors (unsorted, duplicate validator, failing rotation, wrong predecessor, wrong export block), `restart::importer_recomputes_committee`.

C6. **Successor adoption and resume.** With the old node stopped, installing the verified release does the following, in order:
1. **Predecessor eligibility.** Apply K1 steps 1–6 for the old chain at the node's current epoch there (K0). If they would retire the key, retire it (K5) and stop. A retired key never carries over.
2. **Persist the genesis.** Store the verified genesis and snapshot durably, and sync.
3. **Rebind.** If BINDING's `chain_id` is the genesis's `previous_chain_id`, rebind the signer record atomically, in one sync, to BINDING = (new `chain_id`, 0, 0). Any other BINDING is left alone, and K1 step 4 then retires the key.

**Recovery is idempotent.** On start, if a durable adopted genesis exists and BINDING still names its previous chain, the node repeats steps 1 and 3. If BINDING already names the new chain, the node starts on the new chain. A crash between steps can therefore neither erase a retirement trigger nor retire a healthy key. The node then starts with its carried-over or replacement key. The new chain resumes by ordinary consensus once validators holding ≥ Q of epoch 0's weight are online; there is no other resume rule. Old-chain signatures never count, because every signature context binds the chain ID, and journal partitions are named by the full chain ID.
- Proved by: `restart::adoption_rebinds_atomically`, `restart::adoption_crash_before_sync_retries`, `restart::adoption_crash_between_genesis_and_rebind_resumes`, `restart::adoption_retires_ineligible_predecessor_key`, restart drill T7.

C7. **Wallets.** A wallet moves to the new chain only through the release-key-signed genesis. If it holds a verified old-chain finality certificate above `export_height`, it warns and lists its own transactions in blocks above the export point as lost. It drops unsent and pending old-chain transactions and re-signs only on the user's request.
- Proved by: wallet tests `restart_warns_on_later_certificate`, `restart_drops_old_chain_tx`.

C8. **Loss case.** A block finalized on the old chain above the export point but held by no reporting operator is lost; its transactions are not on the new chain. This is the documented cost of a coordinated restart (design, Coordinated restart).
- Proved by: restart drill T7, run with one finalized block withheld from all reports.

## Failure handling

| Event | Result |
| --- | --- |
| Crash, power cut or WSL2 shutdown at any point | Restart under J2, J3, K0 and K1; no conflicting vote (A1) |
| Torn tail or torn interior page from an in-flight sync | Commonware truncates that section to its last valid entry (J4). Safe, because unsynced votes were never sent |
| Damage that is detected and not repaired (decode failure, conflicting own votes for one view on replay, I/O error, both signer-record copies invalid) | Node stops (J4, K2); persistent; rotation is the way back |
| A checksum failure in synced journal data | Detected but repaired as a torn write: open finding F1 |
| Signer record or journal missing, older or from another chain | Retire (K1) |
| Retirement interrupted | Completed on the next start (K5) |
| Disk full | Commonware's sync fails and the voter panics (CW `actor.rs:356-360`); the node stops before publishing |
| Malformed or oversized rotation, report or genesis | Rejected deterministically (R1, C2, C5) |

## Security argument

**Assumptions:**
- A1;
- more than two-thirds of each epoch's frozen weight is honest;
- authority and release keys stay offline and uncompromised;
- the pinned Commonware code behaves as cited.

**Argument:**
- **No conflicting vote:**
  - every vote is durable before it is sent (J1);
  - restart restores every decision (J2) and never re-enters finalized views (J3), on durable epoch state (K0);
  - Commonware's exclusions (X1–X3) then forbid every pair in the conflict table (D4);
  - a retry re-creates identical bytes (D1), so it is never a second message.
- **Loss detection:**
  - a lost or older journal, or a record from another chain, shows up through BINDING, which changes only after durable votes (K3) or atomically on an eligible adoption (C6), so K1 sees it. A joint rollback of the record and journal does not (AR3);
  - corruption that is detected and not repaired, including conflicting own votes on replay (Patch 4), stops the node and stays stopped (J4, K2);
  - a detected loss retires the key on this machine, even across a crash during retirement (K5).
- **Fencing:**
  - the retired key leaves the committee at the next freeze (R3) and can never return (R2);
  - a coordinated restart changes the chain ID (C5), so no old-chain signature counts on the new chain, and retired keys are replaced through the same transition (C4).
- **Evidence:**
  - D4 makes evidence a property of decoded messages, so neither encoding malleability nor deterministic retries can frame an honest validator.
- **What remains:** O1 stays open with F1 and AR1–AR5.

## Open finding

**F1:** journal damage inside one section.
- **What happens:** a checksum failure in synced journal data is detected, but Commonware cannot tell it from a crash's torn write, so it truncates the section instead of stopping (J4; CW `paged/mod.rs:150-152`, `variable.rs:2311-2370`).
- **Why it matters:** if the truncated entries held a sent vote in a still-active view, the node can sign a conflicting vote.
- **Status:** this is an explicit, time-boxed exception to "corruption stops the node". It must be closed before M5, by an upstream Commonware fix (issue draft in `docs/spec/consensus.md`) or by Kestrel's own (decision 0004).

## Accepted gaps

- **AR1:** storage that acknowledges a flush and later loses the data, including a WSL2 host that does not pass flushes to the drive. No software test detects it (design, Security model).
- **AR2:** a copy of the key voting on another machine has no local signal until M3 brings on-chain evidence (K4). Before that, A1 alone holds. Reassess with proof of possession before M5.
- **AR3:** a rollback that K1 cannot see, caused by restoring a backup, a filesystem or VM/WSL snapshot, or by AR1, after which the node is started without the wizard. Two cases:
  - the signer record and the journal are rolled back together, to any earlier point and in any epoch, with or without the handoff records;
  - the current epoch's journal alone is rolled back to an earlier, non-empty state within the epoch BINDING records.

  K1 compares the journal only with the signer record, and Kestrel keeps no durable record outside the data directory, so the restored pair looks consistent. This breaks A1. The hard rule "a restored or copied consensus key is retired" is enforced by the wizard, which always makes a new key, not by detection. The guides say to restore a validator only through the wizard and never to snapshot-roll-back its data directory (decision 0005).
- **AR4:** the journal is deleted or lost between the first durable vote of an epoch and the BINDING write (K3). K1 then sees an older BINDING and starts with an empty journal. The window is one `Metadata` sync, once per epoch.
- **AR5:** the deterministic ML-DSA variant gives up fresh signing randomness, which FIPS 204 §3.4 says helps against side channels, especially fault attacks. Home validators are not exposed to physical fault injection by others (decision 0003).

## Test plan

**Shared harness.** T1, T4, T5, T10, T11, T13 and T14 run in `sim/` under Commonware's deterministic runtime with storage fault injection (`FaultConfig`, as used at CW `storage/src/journal/segmented/variable.rs:1959`). T2, T3, T6, T7, T8 and T13 run as S5 drills on real home PCs, on Linux and on Windows under WSL2. T12 and T15 are unit tests and vectors. Each drill is scripted, and its pass bar has two parts:
- no conflicting vote, checked with the D4 conflict table over every node's journal and all observed votes;
- no finalize vote for a block before that block is executed, validated and durably stored (hard rule "Finalizing").
  - It is checked from one ordered event trace per node: the node records `block_durable(height, digest)` after the block store's sync returns, and `finalize_sent(view, digest)` when a finalize leaves the voter, into the same in-process ordered log.
  - In `sim/` the deterministic runtime gives the order directly.
  - File timestamps are not used.

Unit tests and vectors are named under each rule.

| Test | What it does | Rules proved |
| --- | --- | --- |
| T1 Crash at every flush point | For every sync in the voter loop, the signer-record syncs (K3, K5, K6, C6) and the handoff sync (K0): crash before, during (torn) and after. Restart and continue for 100 views. | J1–J4, D1, X1–X3, K0, K3, K5, K6, A1 |
| T2 Restore from backup | Back up a running validator's data directory, run on, then restore it: (a) through the wizard; (b) started directly in a later epoch; (c) started directly in the same epoch. | K6 (a: a new key, the old one never signs); AR3 documented (b, c: not detected) |
| T3 Two machines, one key | Copy the signer record and journal to a second machine and start both. Before M3, record the conflicting votes and check that peers block the equivocator; from M3, expect K4 retirement. | D4, K4, AR2 |
| T4 Whole-committee power loss | Cut power to all validators within 100 ms; restart together and in random order. | J2, J3, D1, K0, A1 |
| T5 Filesystem rollback | Roll back (a) the journal only, (b) the signer record only, (c) both, to snapshots in the same epoch and in an earlier epoch, with and without the handoff records. | K1: a to an earlier epoch or to an empty partition (step 6 retires); b in either epoch (safe start, the journal is intact). AR3 documented: a within the same epoch to a non-empty prefix; c in every case (not detected). |
| T6 Windows host under WSL2 | Host sleep mid-view, then wake after 10 s, 10 min and across an epoch boundary; `wsl --shutdown` mid-view; host power cut. | J2, A1, K0, K1; voter clock-jump rule (design) |
| T7 Restart drill | Retire keys until available weight < Q, then run C1–C8 end to end, with: one block withheld (C8); one wallet holding a later certificate (C7); a duplicate reporter whose older report arrives last; one validator sending two different rotations; a report from a non-member; a report for another declaration; an oversized report and one with nine handoff records; two rotations naming the same new key; a node whose old-chain journal is missing at adoption; carried-over keys voting on the new chain. | H1, H2, C1–C8, R1, R2, K1 |
| T8 Flush test | Each A2 check fails one at a time, on Linux and in WSL2 (including a data directory under `/mnt/c`). | A2 |
| T9 Rotation | A valid rotation, every R1 rejection, a second rotation replacing a pending one, a key reused after retirement. | R1–R4 |
| T10 Epoch boundary | Crash between the durable handoff and engine start, and between engine start and the first vote, at an epoch boundary. | K0, K1, K3 |
| T11 Successor adoption | Crash before step 2, between steps 2 and 3, and after step 3 of C6; adopt with a missing old-chain journal (retires, no rebind); start with a BINDING from an unrelated chain; start the old chain after adoption (refused, not retired). | C6, K1 |
| T12 Journal page damage | Corrupt an interior page of a synced section. Expect truncation: this documents F1 until it is fixed, and then flips to expect a stop. | J4, F1 |
| T13 Committee power cuts at transitions | Cut power to the whole committee at each of: just after a handoff sync; just before and just after the first vote of an epoch; between that vote and its BINDING sync; just before and just after the successor-adoption sync. On restart, every healthy key must survive (no false retirement), and after adoption, starting the old chain must refuse without retiring. | K0, K1, K3, C6 |
| T14 Storage failures | (a) Crash before, between and after both retirement syncs (K5), for a record with and without BINDING; then either start, or run `rotate-key` directly before any start. (b) A non-empty same-epoch journal rollback and a joint rollback (both document AR3). (c) Journals holding a nullify and a finalize for one view, two different own notarizes, and two different own finalizes, each pair in both orders (stop); and an own notarize with a certificate for another proposal (no stop). (d) Disk full during a journal sync and during a signer-record sync. | K5, K6, J4, Patch 4, AR3, failure table |
| T15 Evidence and chain separation | Votes with alternate encodings of one subject (never evidence, and rejected if non-canonical). A nullify and a finalize for one view (evidence). Two notarizes for different proposals (evidence). Old-chain votes and old-chain transactions sent to the successor chain (rejected). | D1, D4, C6 |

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
  - `validator` is the 24-byte account hash.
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
- `validator` is the 24-byte account hash;
- 48 h, 60 s, 30 ms and 1 MiB are testnet defaults that S5 tunes;
- on retirement the node exits with a message naming `kestrel validator rotate-key`;
- Windows validators run under WSL2;
- offline keys are standalone SLH-DSA.

## Changelog

- 2026-12-08: first draft.
- 2026-12-08: owner review: keys carry over at a coordinated restart and only retired keys rotate; open questions resolved; `rotate-key` named.
- 2026-12-08: Codex review fixes:
  - Windows validators under WSL2; the write-cache property check removed;
  - F1 made an open finding;
  - atomic rebinding on successor adoption, a "no vote yet" state, and the full chain ID in journal names;
  - a durable handoff before voting (K0);
  - same-epoch rollback made an explicit gap;
  - signed, once-counted, size-bounded restart reports;
  - restart rotations through R1/R2;
  - resuming an interrupted retirement;
  - the conflict table with kind bytes and canonical decoding;
  - citations corrected;
  - tests T10–T12 added.
- 2026-12-08: second pass against the saved Codex findings:
  - replay checks stated exactly (J2, J4);
  - conflicts defined by view slot and (kind, subject), with canonical point decoding;
  - old-chain refusal after adoption;
  - report quorum counted only from frozen committee members and anchored at the checkpoint, with handoff records capped at 8;
  - importers re-apply rotations sequentially;
  - AR3 broadened;
  - tests T13–T15 and the finalize-before-storage pass bar added.
- 2026-12-08: third pass after Codex's re-review at `36ec2a5`. Owner decisions:
  - Patch 4 makes replay stop on conflicting own votes (decision 0010);
  - AR3 widened to joint rollback in any epoch;
  - restart reports carry a declaration ID.

  Fixes:
  - C6 checks predecessor eligibility, persists the genesis before rebinding, and recovers idempotently;
  - K5 always leaves a retirement marker, and `rotate-key` resumes cleanup;
  - USB detection scoped to guest-visible devices in WSL2;
  - the finalize pass bar uses an ordered event trace;
  - T2, T5, T7, T11 and T14 corrected or extended.
- 2026-12-08: owner reverted stacked-device resolution in A2. It served only the removed write-cache check, and the flush-latency test times syncs on the data folder itself, which covers whatever lies beneath.
