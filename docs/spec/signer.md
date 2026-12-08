# Spec: signer

Status: draft
Owner approval: pending

## Purpose

The signer decides when a validator may sign a consensus vote and what it keeps so that it never signs two conflicting votes. Kestrel keeps the safety work in Commonware Simplex's own vote journal and adds only what Commonware lacks. That means deterministic signatures, so a retry is byte-identical; a small signer record that detects a missing or older journal; permanent key retirement; key rotation through the offline authority key; halt detection; and a coordinated restart when too little signing weight remains. This closes risk O1 (cloned or rolled-back signing state can double-sign) as far as a home validator can. What it cannot close is listed under accepted risks.

## Scope

**Covers:**
- the vote journal guarantees Kestrel relies on;
- what is signed and re-sent;
- the cross-view exclusions;
- the restart assumptions and the setup wizard's flush test;
- the signer record and key retirement;
- the rotation authorization and its effect;
- halt detection;
- coordinated restart by state export;
- the S5 test plan.

**Does not cover (owned elsewhere):**
- the composite signature context layout for votes, suite registry and canonical encodings (crypto spec);
- Patch 2's certificate format and the equivocation comparison (consensus spec);
- the transaction envelope, chain ID and genesis formats (protocol spec);
- the committee freeze point and slashing evidence (staking and handoff spec, M3);
- release-key formats other than the restart genesis (wallet-trust spec).

**Not built:** same-chain disaster recovery, proposer signatures (decision 0002), any Commonware storage patch (decision 0004), and machine binding of keys (decision 0005).

## Definitions

- **CW `path:line`**: a location in `commonwarexyz/monorepo` at `2a4fd93` (tag v2026.11.0). Voter paths are under `consensus/src/simplex/actors/voter/`.
- **Vote**: a Simplex `notarize(proposal)`, `nullify(round)` or `finalize(proposal)` signed by this validator's consensus key.
- **Slot**: (chain ID, epoch, view, vote kind).
- **Journal**: Simplex's write-ahead log, one Commonware segmented journal per epoch partition, with one section per view (CW `actor.rs:321-336`, `config.rs:208-212`).
- **Signer record**: the Commonware `Metadata` partition `signer` that holds the consensus key and its binding (format below).
- **Consensus key**: the validator's hot RFC 10073 MLDSA44-Ed25519 key, used for votes and the validator handshake.
- **Authority key**: the validator's offline SLH-DSA-SHA2-128s key, from its own mnemonic. It signs rotation authorizations only.
- **Release key**: the owner's offline hash-based key (trust anchor). It signs the restart genesis.
- **W, Q**: an epoch's total frozen weight, and the quorum ⌊2W/3⌋ + 1.
- **Retire**: permanently stop a consensus key from signing on this machine and require a new key through rotation.

## State and formats

### Vote bytes (Commonware's encoding; Kestrel adds deterministic signing)

- **Signed subject** (CW `consensus/src/simplex/types.rs:197-205`):
  - notarize and finalize sign a `Proposal` = `Round` ‖ parent `View` ‖ payload digest (CW `types.rs:732-738`);
  - nullify signs a `Round`;
  - `Round` = epoch ‖ view (CW `consensus/src/types.rs:849-854`);
  - epoch and view use Commonware's `UInt` varint (CW `consensus/src/types.rs:132-136`, `473-477`);
  - the payload digest is the 32-byte SHA-256 block digest.
- **Domain separation:** each vote kind signs under the namespace plus `_NOTARIZE`, `_NULLIFY` or `_FINALIZE` (CW `consensus/src/simplex/scheme/mod.rs:145-174`). Kestrel's Patch 2 scheme maps the namespace into the composite context with role `vote` (crypto spec).
- **Sent bytes:** a vote is sent as the Commonware encoding of the subject plus an `Attestation` (signer index and signature) (CW `types.rs:1157-1162`; `cryptography/src/certificate.rs:115-120`).
- **Signature:** the RFC 10073 MLDSA44-Ed25519-SHA512 composite.
  - The ML-DSA half uses FIPS 204's deterministic variant, rnd = {0}^32 (FIPS 204 §3.4; Algorithm 2 line 5).
  - RFC 10073 §3.2 step 4 calls `ML-DSA.Sign(mldsaSK, M', mldsa_ctx=Label)` without fixing rnd, and §10.2 adds no requirement on the components.
  - Ed25519 is deterministic.
  - The same key and subject therefore always give the same bytes (decision 0003).

### Signer record (Commonware `Metadata`, partition `signer`)

Commonware `Metadata` keeps two checksummed copies and commits each sync atomically (CW `storage/src/metadata/mod.rs:1-40`). If both copies fail validation, it returns `Corruption` instead of an empty store (CW `storage/src/metadata/storage.rs:99-112`). Keys are Commonware `U64`; values are fixed-layout byte arrays.

| Key | Name | Value layout (big-endian) | Written |
| --- | --- | --- | --- |
| 1 | KEY | `suite: u16` ‖ `len: u16` ‖ `secret: [u8; len]`. For suite `0x0001` (MLDSA44-Ed25519-SHA512, provisional until the crypto registry), `len = 64` and `secret` = RFC 10073 §4 SerializePrivateKey (ML-DSA seed 32 ‖ Ed25519 private key 32). | Once, by the wizard |
| 2 | BINDING | `chain_id: [u8; 32]` ‖ `last_voted_epoch: u64` | On the first durable own vote of each epoch (K3) |

No other keys exist. Absent KEY means this node does not vote. Absent BINDING means this key has never voted.

### Journal partition name

`voter-<chain_id hex, first 8 bytes>-<epoch, decimal>`. This is unique per epoch, as Commonware requires (CW `config.rs:208-212`).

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
| `release-genesis` | Release key | The chain being restarted (old chain) | 58 |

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

That is 1,381 bytes for suite `0x0001`. The authority signature is SLH-DSA-SHA2-128s over these bytes with `ctx(authority-rotate, chain_id)`: 7,856 bytes.

### Rotate-consensus-key transaction

- **Envelope:** an ordinary transaction (protocol spec) of type *rotate consensus key*. Any account may send and pay for it, normally the validator's fee key.
- **Payload:** `authorization (1,381) ‖ authority_signature (7,856)` = 9,237 bytes for suite `0x0001`.
- **Why it splits this way:** the offline step has no validity window; replay is stopped by `rotation_seq` (decision 0006).

### Ever-registered key set (execution state)

- **Entry:** `H = SHA-256("KESTREL-CONSENSUS-KEY" ‖ key_suite u16 BE ‖ key bytes)`, 32 bytes each.
- **Lifetime:** entries are never removed. The set is part of the canonical state root and is carried by a restart export.

### Restart report (produced by `kestrel validator restart-report`)

A file holding:
- the highest finality certificate the node holds, with the header it certifies;
- the epoch handoff records needed to verify that certificate from the node's checkpoint;
- only if this node's key is retired: the rotation authorization for its replacement key, signed by the authority key (K6).

The report needs no channel authentication, because every part verifies on its own.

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
| `rotations`: authorization ‖ signature for each retired key, 9,237 bytes each for suite `0x0001` | variable |

- **New chain ID:** `chain_id = SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)`. Because `previous_chain_id` is in the body, the new ID always differs from the old one.
- **Release signature:** SLH-DSA-SHA2-128s over `genesis_body` with `ctx(release-genesis, previous_chain_id)`.
- **Ownership:** every chain's ID is the hash of its genesis, restart or not. The protocol spec owns the other genesis fields and the general derivation; this layout is the restart case.

## Rules

### Journal guarantees (Commonware, as pinned)

J1. A locally built vote is appended to the journal and the section is synced before the vote reaches the batcher, the reporter or the network.
- Each event-loop iteration appends to one section and syncs it with a single sync before publishing (CW `actor.rs:313-362`, `1415-1462`).
- `notify` asserts that the journal is synced (CW `actor.rs:974-987`).
- `publish_vote` requires a prior sync (CW `actor.rs:365-391`).
- The reporter sees local votes only after they are durable (CW `config.rs:191-193`).
- Proved by: `sim::signer::vote_never_leaves_before_sync` (crash injected at every sync).

J2. On restart the voter replays the journal of its epoch partition and restores its own notarize, nullify and finalize decisions, the certificates and the certification results (CW `actor.rs:1110-1181`, `state.rs:860-899`, `round.rs:806-859`).
- A restored round never re-signs a slot it already voted.
- It does not re-seed the batcher with replayed votes. A cluster-wide stop recovers through timeouts (CW `actor.rs:1171-1179`).
- Proved by: `sim::signer::replay_restores_decisions`.

J3. Floor behaviour:
- the voter resumes from the highest finalization in its journal, or from the configured floor if that is higher;
- it skips replayed artifacts at or below the floor (CW `config.rs:89-95`, `actor.rs:1098-1131`);
- it journals and syncs the floor finalization when the journal holds none at or above it (CW `actor.rs:1190-1197`);
- it prunes sections below the retention window behind the last finalized view (CW `actor.rs:284-311`, `config.rs:248-250`);
- it never votes at or below the last finalized view (CW `state.rs:765-769`).
- Proved by: `sim::signer::floor_only_moves_forward`.

J4. Failure handling on replay:
- **Stops the voter:** a journal that cannot be opened or replayed, a complete entry that fails to decode, or a replayed vote that conflicts with another replayed vote (CW `actor.rs:1084`, `1114`, `1181`; `storage/src/journal/segmented/variable.rs:405-407`; `round.rs:809-845`).
- **Repaired by truncation:** a torn page and every later page of the same section (CW `variable.rs:405-407`, `660-737`; test `variable.rs:2311-2370`). Commonware's crash model allows an interior torn page during an in-flight sync (CW `runtime/src/utils/buffer/paged/mod.rs:150-152`).
- **Never lost by a torn rewrite:** the durable prefix of a partial page (CW `paged/mod.rs:30-49`).
- Kestrel runs the runtime with `catch_panics` false (the default, CW `runtime/src/tokio/runtime.rs:183`), so a voter panic stops the node.
- Proved by: `sim::signer::conflicting_journal_stops_node`, `sim::signer::undecodable_entry_stops_node`.

### What Kestrel adds to votes

D1. Every vote signature is deterministic: the same key and subject give the same bytes. A nullify retry re-signs every time, including after a restart (CW `state.rs:545-566`, `round.rs:578-585`), and Commonware requires deterministic schemes because it compares encoded votes (CW `config.rs:158-160`). A retry therefore produces bytes identical to the first attempt and to the journal entry.
- Proved by: vector `crypto/vectors/composite-deterministic.json` (the same key and message signed twice give identical bytes); `sim::signer::nullify_retry_identical_after_restart`.

D2. No signature leaves the process except a vote produced through the Simplex voter (J1) or a handshake signature (handshake spec). The Patch 2 scheme's `sign` is the only signing path for votes. Test-only signing helpers are `#[cfg(test)]` and absent from release builds.
- Proved by: `kestrel-signer` unit test `release_build_has_no_test_signer` (build check), plus review.

D3. There is no proposer signature. A leader commits to a proposal only through its notarize vote. Commonware relays a proposal before that vote is durable and may relay a different payload after a crash (CW `consensus/src/simplex/mod.rs:886-891`; `actor.rs:781-796`). Neither payload is signed, so a crash produces no slashable artifact (decision 0002).
- Proved by: `sim::signer::leader_crash_between_relay_and_sync_is_not_equivocation`.

D4. Equivocation evidence is two votes by one key whose signed messages differ in the same slot:
- two notarizes for different proposals;
- two finalizes for different proposals;
- a nullify and a finalize for the same view.

Two encodings of one message are never evidence. Verifiers reject non-canonical encodings of both signature halves and of public keys: a decode followed by re-encoding must reproduce the input bytes exactly. ZIP-215 verification in `ed25519-consensus` alone accepts some non-canonical encodings. The consensus spec must check Commonware's encoded-vote comparison (CW `config.rs:158-160`) against this rule (decision 0003).
- Proved by: vectors `crypto/vectors/noncanonical-reject.json`; `consensus` unit test `same_message_two_encodings_not_evidence`.

### Cross-view exclusions (Commonware's, pinned by Kestrel tests)

X1. At most one notarize per (epoch, view). There is no notarize after a nullify in that view (CW `round.rs:747-769`); replay restores the "notarize sent" flag (CW `round.rs:808-818`).
- Proved by: `sim::signer::one_notarize_per_view_across_restart`.

X2. At most one finalize per (epoch, view), and none for a view at or below the last finalized view (CW `round.rs:774-802`, `state.rs:765-769`).
- Proved by: `sim::signer::one_finalize_per_view_across_restart`.

X3. Never nullify and finalize the same view:
- no nullify after a finalize (CW `round.rs:578-585`);
- no finalize after a nullify (CW `round.rs:778-780`);
- the same-term finalize gate (CW `state.rs:776-787`; `consensus/src/simplex/mod.rs:191-211`);
- replay rejects either order (CW `round.rs:819-845`).
- Proved by: `sim::signer::nullify_finalize_exclusive_across_restart`.

### Restart assumptions

A1. An ordinary restart trusts the journal and the signer record under exactly two assumptions:
- **one machine per key:** only one process, on one machine, ever holds a given consensus key;
- **storage keeps what it reports as flushed:** after `fdatasync` returns on Linux, or `FlushFileBuffers` (`sync_all`) on Windows, the bytes survive power loss. Commonware uses these calls (CW `runtime/src/storage/tokio/blob.rs:166-175`; directory sync `runtime/src/storage/mod.rs:78-95`).

Under A1, a crash, a power cut or a whole-committee power loss followed by a simultaneous restart never produces a conflicting vote.
- Proved by: S5 tests T1 and T4.

A2. The wizard's flush test refuses a data directory that fails any check below. Constants are testnet defaults that S5 tunes; operators cannot configure them.

| Check | Linux | Windows |
| --- | --- | --- |
| Filesystem | ext4, xfs or btrfs (`statfs` magic) | NTFS (`GetVolumeInformationW`) |
| Local device | Not network, FUSE, tmpfs or overlay; not USB-attached (`/sys/block/<dev>` transport) | `GetDriveTypeW` = `DRIVE_FIXED`; bus type not USB (`IOCTL_STORAGE_QUERY_PROPERTY`) |
| Flushes enabled | No `nobarrier` or `barrier=0` in `/proc/self/mountinfo` | Write-cache property has `UserDefinedPowerProtection` false (that is, "Turn off Windows write-cache buffer flushing" is off) |
| Flush latency | 64 × (append 4 KiB, `fdatasync`) in the data directory: p99 ≤ 30 ms | 64 × (append 4 KiB, `FlushFileBuffers`): p99 ≤ 30 ms |
| Directory durability | Create, rename and directory `fsync` succeed | Create and rename succeed; S5 confirms Commonware's directory sync on NTFS |

Software cannot prove that a drive honours flushes. A drive that acknowledges a flush and then loses the data passes this test; that is accepted risk AR1.
- Proved by: `kestrel-node` wizard unit tests per check on both operating systems (fault-injected `statfs` and mountinfo fixtures).

### Signer record and key retirement

K1. Before starting the Simplex engine for epoch `e` on chain `c`, the node reads the signer record and applies, in order:
1. no KEY: run without voting;
2. BINDING present and `chain_id ≠ c`: if `c`'s genesis is a restart genesis whose `previous_chain_id` equals BINDING's `chain_id`, treat BINDING as absent (the key carried over, C4); otherwise retire;
3. BINDING present and `last_voted_epoch > e`: retire (the journal or state is older than this key's last vote);
4. BINDING present, `last_voted_epoch = e`, and partition `voter-…-e` holds no blob: retire (missing journal);
5. otherwise start.

Commonware opens an absent partition as an empty journal without error (CW `storage/src/journal/segmented/manager.rs:280-300`). This check is the only thing that tells a lost journal from a new one.
- Proved by: `kestrel-signer` tests `retire_on_chain_mismatch`, `carry_over_on_restart_genesis`, `retire_on_older_epoch`, `retire_on_missing_partition`, `start_on_new_epoch`.

K2. A journal that Commonware cannot replay (J4) stops the node. Because the failure persists, every restart stops again. The operator's path out is K6. If the operator deletes the partition instead, K1 step 4 retires the key.
- Proved by: `sim::signer::damaged_journal_stays_stopped`, then `retire_on_missing_partition`.

K3. When the reporter delivers this node's first own vote of epoch `e` (after it is durable, CW `config.rs:191-193`) and BINDING is absent or older than `e`, the node writes BINDING = (`c`, `e`) and syncs the record. This write never delays voting. A crash before it lands leaves BINDING older and the journal non-empty, which K1 accepts.
- Proved by: `sim::signer::binding_written_after_first_vote`, with a crash injected between the vote sync and the record sync.

K4. When finalized state records double-vote evidence against this node's current consensus key (staking spec, M3), the node retires the key. Before M3 there is no signal for a copy of the key voting elsewhere (accepted risk AR3).
- Proved by: M3 test `retire_on_own_slashing_evidence`.

K5. Retiring means:
- remove KEY from the signer record;
- sync the record twice, so that both Commonware `Metadata` copies are rewritten (each sync writes the next version to the other copy, CW `storage.rs:358-362`);
- drop the in-memory key;
- exit with a clear message naming the reason and the command, for example: `Consensus key retired (journal missing for epoch 41). Run kestrel validator rotate-key to register a new key with your authority key.`

A retired key is never written back; there is no un-retire path.
- Proved by: `kestrel-signer` test `retired_key_absent_from_both_copies`.

K6. `kestrel validator rotate-key` retires any existing key (K5), generates a new one, and writes the rotation authorization for the operator to sign offline. The setup wizard takes the same path. It never reuses a consensus key, so a restored disk that goes through the wizard always gets a new key.
- Proved by: CLI tests `rotate_key_never_reuses_existing_key`, `setup_never_reuses_existing_key`.

### Rotation

R1. A rotate-consensus-key transaction is valid only if all of these hold:
- `validator` exists;
- `rotation_seq` equals the stored value + 1;
- the authority signature verifies under the validator's stored SLH-DSA public key with `ctx(authority-rotate, c)`;
- `key_suite` is allowed;
- `new_key` is canonical and its Ed25519 half is neither weak nor small-order (crypto spec);
- `H(new_key)` is not in the ever-registered set.
- Proved by: execution vectors `rotation-valid.json` and `rotation-reject-*.json`, one per failed condition.

R2. Applying a valid rotation:
- sets the validator's pending consensus key to `new_key`, replacing any earlier pending key;
- increments `rotation_seq`;
- adds `H(new_key)` to the ever-registered set immediately.

Registration also adds its key's hash. A key whose hash is in the set can never be registered or rotated to again.
- Proved by: `execution::rotation_burns_key_hash`, `execution::pending_rotation_replaced`.

R3. The pending key takes effect in the first committee frozen after the rotation's block, normally the next epoch (freeze point: staking spec). From that epoch, the old key is not a committee member, its votes count for nothing, and peers refuse it on the consensus channel. In the remaining views of the current epoch, the old key still holds its frozen weight. Its honest holder has retired it, so that weight is unavailable (see H1).
- Proved by: `sim::signer::rotation_effective_next_epoch`, `sim::signer::old_key_votes_ignored_after_rotation`.

R4. Authority keys sign only rotation authorizations, under role `authority-rotate`. The consensus key never signs under an authority or release role, and the authority key never signs a vote.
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
- Proved by: CLI snapshot test.

### Coordinated restart

C1. **Trigger.** The owner declares a coordinated restart when the chain is halted (H1) and the missing weight cannot return, for example because retired keys cannot be replaced while the epoch handoff itself needs Q. The declaration names the old chain ID and a report deadline 48 h later.
- Proved by: restart drill T7 (procedure).

C2. **Reports.** Each operator stops the old node and runs `kestrel validator restart-report`. An operator whose key is retired first runs `kestrel validator rotate-key` (K6) and signs the authorization offline, with `rotation_seq` = stored + 1 under the old chain ID; the report then includes it. Healthy keys carry over and need no authorization. The owner verifies every report and discards any that fail.
- Proved by: `restart::report_roundtrip`, `restart::invalid_report_rejected`.

C3. **Export point.** Collection ends when every operator has reported or the deadline passes, whichever is first, but never before reports from validators holding ≥ Q of the halted epoch's weight are in. The export point is the highest finality certificate among the valid reports.
- Proved by: `restart::export_point_is_highest_valid_certificate`.

C4. **Export.** The owner exports the canonical state at the export block, checks its root against `export_state_root`, and builds the genesis body:
- each valid rotation replaces that validator's key (it must also pass R1 against the exported state); every other key carries over unchanged;
- the epoch-0 committee is computed by the normal staking rules from the exported state;
- balances, stake, accounts, nonces and the ever-registered set carry over unchanged.
- Proved by: `restart::export_reproducible` (two exports of the same block give identical bytes), `restart::retired_keys_replaced_others_carried`.

C5. **Release.** The owner signs the genesis body with the release key (`ctx(release-genesis, previous_chain_id)`) and ships it, with the snapshot hash, as a signed release. A node accepts the new chain only if:
- the release signature verifies;
- `chain_id` equals the derivation above;
- the snapshot hashes to `snapshot_hash` and its root equals `export_state_root`.
- Proved by: `restart::genesis_rejects_*` vectors.

C6. **Resume.** Operators install the release and start the node with its carried-over or replacement key. A carried-over key's signer record is rebound on its first vote (K1 step 2, K3). The new chain resumes by ordinary consensus once validators holding ≥ Q of epoch 0's weight are online. There is no other resume rule. Old-chain signatures never count, because every signature context binds the chain ID.
- Proved by: restart drill T7.

C7. **Wallets.** A wallet moves to the new chain only through the release-key-signed genesis. If it holds a verified old-chain finality certificate above `export_height`, it warns and lists its own transactions in blocks above the export point as lost. It drops unsent and pending old-chain transactions and re-signs only on the user's request.
- Proved by: wallet tests `restart_warns_on_later_certificate`, `restart_drops_old_chain_tx`.

C8. **Loss case.** A block finalized on the old chain above the export point but held by no reporting operator is lost; its transactions are not on the new chain. This is the documented cost of a coordinated restart (design, Coordinated restart).
- Proved by: restart drill T7, run with one finalized block withheld from all reports.

## Failure handling

| Event | Result |
| --- | --- |
| Crash or power loss at any point | Restart under J2, J3 and K1; no conflicting vote (A1) |
| Torn tail or torn interior page from an in-flight sync | Commonware truncates that section to its last valid entry (J4); safe, because unsynced votes were never sent |
| Damage Commonware detects (decode failure, conflicting replay, I/O error, both signer-record copies invalid) | Node stops (J4, K2); persistent; rotation is the way back |
| Damage Commonware cannot tell from a torn page (single-section loss of synced data) | Silently truncated: accepted risk AR2 |
| Signer record or journal missing, older or from another chain | Retire (K1) |
| Disk full | Commonware's sync fails and the voter panics (CW `actor.rs:356-360`); the node stops before publishing |
| Malformed rotation, report or genesis | Rejected deterministically (R1, C2, C5) |

## Security argument

**Assumptions:**
- A1;
- more than two-thirds of each epoch's frozen weight is honest;
- authority and release keys stay offline and uncompromised;
- the pinned Commonware code behaves as cited.

**Argument:**
- **No conflicting vote:**
  - every vote is durable before it is sent (J1);
  - restart restores every decision (J2) and never re-enters finalized views (J3);
  - Commonware's exclusions (X1–X3) then forbid a second, different message in any slot;
  - a retry re-creates identical bytes (D1), so it is never a second message.
- **Loss detection:**
  - a lost or older journal shows up through the signer record, which changes only after durable votes (K1, K3);
  - detectable corruption stops the node and stays stopped (J4, K2);
  - a detected loss retires the key on this machine (K5).
- **Fencing:**
  - the retired key leaves the committee at the next freeze (R3) and can never return (R2);
  - a coordinated restart changes the chain ID (C4, C5), so no old-chain signature counts on the new chain, and retired keys are replaced in the new genesis.
- **Evidence:**
  - D4 makes evidence a property of messages, so neither encoding malleability nor deterministic retries can frame an honest validator.
- **The remaining gaps** are exactly the accepted risks below.

## Accepted risks

- **AR1:** a drive that acknowledges a flush and later loses the data. No software test detects it (design, Security model).
- **AR2:** synced journal data lost inside one section looks the same as a torn page, and Commonware truncates it (CW `paged/mod.rs:150-152`, `variable.rs:2311-2370`). Upstream issue drafted in `docs/spec/consensus.md` (decision 0004).
- **AR3:** a copy of the key voting on another machine has no local signal until M3 brings on-chain evidence (K4); before that, A1 alone holds.
- **AR4:** a whole data directory restored from a backup taken in the current epoch and started without the wizard. Its BINDING and journal are older together, which K1 cannot see. This is a breach of A1; the guides say never to restore a validator data directory.
- **AR5:** a crash between a first-vote sync and the BINDING sync (K3), followed by deletion of the journal.
- **AR6:** the deterministic ML-DSA variant gives up fresh signing randomness, which FIPS 204 §3.4 says helps against side channels, especially fault attacks. Home validators are not exposed to physical fault injection by others (decision 0003).

## Test plan

**Shared harness.** T1, T4 and T5 run in `sim/` under Commonware's deterministic runtime with storage fault injection (`FaultConfig`, as used at CW `storage/src/journal/segmented/variable.rs:1959`). T2, T3, T6 and T7 run as S5 drills on real home PCs, Linux and Windows. Each drill is scripted, and its pass bar is: no conflicting vote in any slot, checked by an equivocation scan of every node's journal and of all observed votes.

| Test | What it does | Rules proved |
| --- | --- | --- |
| T1 Crash at every flush point | For every sync in the voter loop and the signer-record sync, crash before, during (torn) and after. Restart and continue for 100 views. Repeat on both operating systems' storage backends. | J1–J4, D1, X1–X3, K3, A1 |
| T2 Restore from backup | Back up a running validator's data directory, run on, then restore it: (a) through the wizard, (b) started directly. | K1, K6 (a); AR4 documented (b) |
| T3 Two machines, one key | Copy the signer record and journal to a second machine and start both. Before M3, record the conflicting votes and check that peers block the equivocator; from M3, expect K4 retirement. | K4, D4, AR3 |
| T4 Whole-committee power loss | Cut power to all validators within 100 ms, restart together and in random order. | J2, J3, D1, A1 |
| T5 Filesystem rollback | Roll back (a) the journal only, (b) the signer record only, (c) both, to earlier snapshots in the same and in an earlier epoch. | K1 (a, b, earlier-epoch c); AR4 (same-epoch c) |
| T6 Windows sleep and wake | Sleep mid-view and wake after 10 s, 10 min and across an epoch boundary. | J2, A1, K1; voter clock-jump rule (design) |
| T7 Restart drill | Retire keys until available weight < Q, then run C1–C8 end to end, with one block withheld (C8), one wallet holding a later certificate (C7), and carried-over keys voting on the new chain. | H1, H2, K1, C1–C8, R2 |
| T8 Flush test | Each A2 check fails one at a time on each operating system. | A2 |
| T9 Rotation | Valid rotation, every R1 rejection, a second rotation replacing a pending one, a key reused after retirement. | R1–R4 |

## Notes for other specs

- **Crypto:**
  - votes use deterministic ML-DSA (D1);
  - verifiers enforce canonical encodings of both halves and of public keys (D4);
  - composite contexts adopt the context layout above;
  - the suite registry assigns `0x0001`.
- **Consensus:**
  - Patch 2's scheme signs deterministically;
  - equivocation is judged by message, not encoding (D4), checked against CW `config.rs:158-160`;
  - there is no proposer signature (D3).
- **Protocol:** every chain's ID is the hash of its genesis (`SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)`), including testnet resets and the first genesis; the rotate-consensus-key payload; `validator` is the 24-byte account address hash.
- **Execution and staking:** the ever-registered set, `rotation_seq`, the pending key, the freeze point, and double-vote evidence per D4.

## Open questions

1. Is the Windows directory sync in Commonware (CW `runtime/src/storage/mod.rs:78-95`) effective on NTFS? S5 measures it; until then it is unverified.

Resolved by the owner on 2026-12-08:
- the chain ID is the genesis hash for every chain;
- `validator` is the 24-byte account hash;
- 48 h, 60 s and 30 ms are testnet defaults that S5 tunes;
- on retirement the node exits with a message naming `kestrel validator rotate-key`.

## Changelog

- 2026-12-08: first draft.
- 2026-12-08: owner review: keys carry over at a coordinated restart and only retired keys rotate; open questions 1–4 resolved; `rotate-key` named.
