# Consensus

Commonware is pinned at release v2026.11.0, commit `2a4fd93` (published crates `commonware-*` 2026.11.0). No Kestrel patch is applied yet.

## Patches

None applied yet. Patches 1–3 (stake weighting, post-quantum votes, local certificates) are specified in S1. Commonware's journal recovery is used as pinned, and its single-section damage gap is open finding F1, which must close before M5 (decision 0004).

### Patch 4: stop on conflicting own votes at replay

- **Where:** `Round::replay` in `consensus/src/simplex/actors/voter/round.rs:806-845`.
- **Why:** the voter never journals two own notarizes, or two own finalizes, with different proposals for one view. Such a pair is corruption, and the hard rule says corruption stops the node. As pinned, replay ignores a second notarize proposal with a warning (`slot.rs:105-118`) and does not compare finalizes (`round.rs:833-845`). Decision 0010.
- **Change:**
  - the round keeps the proposal of the first replayed own notarize and of the first replayed own finalize;
  - a later replayed own notarize or finalize for that round with a different proposal panics, which stops the node (`catch_panics` false);
  - the same proposal replayed twice is allowed;
  - certificates are not compared with own votes, so a replayed certificate for another proposal is not a conflict.
- **Scope:** the rounds replay restores. Artifacts at or below the replay floor are skipped before `replay` (`actor.rs:1129-1131`). Those views are finalized and never signed again.
- **Tests:**
  - `replay_conflicting_own_notarize_panics` and `replay_conflicting_own_finalize_panics`, each pair in both orders;
  - `replay_same_own_vote_twice_ok`;
  - `replay_own_notarize_with_other_certificate_ok`.
- **Upstream:** issue draft 3 below. Kestrel drops the patch when upstream merges an equivalent check.

## Requirements carried from the signer spec

- **Deterministic votes.** Patch 2's vote scheme signs deterministically (FIPS 204 deterministic ML-DSA; Ed25519). A retry, which Commonware re-signs (`consensus/src/simplex/actors/voter/state.rs:545-566`), must produce identical bytes, as Commonware requires (`consensus/src/simplex/config.rs:158-160`). Decision 0003.
- **Conflict table.** Equivocation is defined only by the signer spec's D4 table, which this spec adopts verbatim. The table is keyed by vote kind byte (`0` notarize, `1` nullify, `2` finalize; `consensus/src/simplex/types.rs:227-242`). It compares votes within one view slot (chain, epoch, view) by (kind, canonically decoded subject), requires canonical Ed25519 point decoding (decompress and re-compress) and canonical ML-DSA decoding, and never treats two encodings of one subject as evidence. Commonware's batcher already raises evidence by comparing proposals (`consensus/src/simplex/actors/batcher/round.rs:262-270`, `336-344`). For same-subject votes with different bytes it only blocks the sender (`round.rs:268-270`, `302-306`, `342-344`). The verifier rejects non-canonical encodings of both halves and of public keys; `ed25519-consensus` (ZIP-215) alone accepts some. Decision 0003.
- **Stop on conflicting own votes at replay.** Patch 4 above; the signer spec's J4 relies on it.
- **No proposer signature.** A leader commits only through its notarize vote. Commonware may send a different payload for the same round after a crash (`consensus/src/simplex/mod.rs:886-891`). Decision 0002.
- **One partition per chain and epoch.** The voter partition is `voter-<chain_id, 64 hex>-<epoch>` (`config.rs:208-212`). The runtime keeps `catch_panics` false, so a voter panic propagates and stops the node (`runtime/src/tokio/runtime.rs:183`, `runtime/src/utils/handle.rs:559-620`).
- **Platforms.** Validators run on Linux, or on Windows under WSL2. Commonware's tokio storage does not build on Windows (decision 0008).

## Upstream issue drafts (Commonware)

### 1. Journal recovery (closes Kestrel open finding F1)

**Title:** segmented journal recovery cannot tell a torn in-flight write from loss of synced data

**Body:**

At `v2026.11.0` (`2a4fd93`), `journal::segmented::variable` recovery treats any page checksum failure as a torn write. It truncates the section at the first invalid page, even when later pages in the section are valid, and recovery succeeds with only a `warn!` (`storage/src/journal/segmented/variable.rs:405-407`, `660-737`). The test `test_segmented_variable_replay_repairs_torn_interior_page_when_reached` (`variable.rs:2311-2370`) shows this: it syncs 15 items, corrupts interior page 1, and replay returns items 0–6, truncates, and `finish()` returns Ok.

The checksum failure is detected, but recovery cannot distinguish it from a torn in-flight write. The paged-blob test helper documents that "a crash during an in-flight fsync can lose an interior page while later pages persist" (`runtime/src/utils/buffer/paged/mod.rs:150-152`). So recovery also silently drops items that were durable before the last sync, for example after bit rot or a filesystem error.

For the Simplex voter this matters, because each section is a view and synced items include the node's own votes (`consensus/src/simplex/actors/voter/actor.rs:313-362`). If a synced vote is truncated and the view is still active after restart, the node can sign a conflicting vote. The voter cannot see that a repair happened.

A simple tail-only rule does not work. The voter writes sections other than the newest, for example certification results for earlier views (`actor.rs:646-666`), so a crash can legitimately tear a non-newest section.

**Possible directions:**
1. Record a durable synced length per section, so recovery can refuse to truncate below it.
2. Have `Recovery` report which sections it repaired, so the voter can refuse more than one. Each voter iteration writes at most one section before syncing (`actor.rs:331-334`).
3. Document the gap as a property of the journal.

We are happy to help with a patch for whichever direction you prefer.

### 2. Windows storage

**Title:** `runtime::storage::tokio` does not build on Windows

**Body:**

At `v2026.11.0` (`2a4fd93`), `runtime::storage::tokio` is gated only on `not(target_arch = "wasm32")` (`runtime/src/storage/mod.rs:161-163`). But `runtime/src/storage/tokio/blob.rs:23` imports `std::os::unix::fs::FileExt` unconditionally, and the non-Linux paths use its positional I/O (`read_exact_at`, `write_all_at`; `blob.rs:354-362`). The durability barrier already has a non-Linux branch that calls `sync_all` (`blob.rs:166-175`), which suggests Windows is meant to be supported.

We run validators on home PCs, including Windows ones, and currently ask Windows operators to use WSL2.

Would you accept Windows support for the tokio storage backend? That means:
- positional I/O through `std::os::windows::fs::FileExt` (`seek_read`/`seek_write`);
- `FlushFileBuffers` as the barrier;
- a defined directory-durability story on NTFS, because `sync_dir` (`runtime/src/storage/mod.rs:78-95`) opens the directory as a file.

We can help test on Windows 11 with NTFS, including power-cut runs.

### 3. Replay accepts conflicting own votes

**Title:** simplex voter: replay should fail on two different own notarizes or finalizes for one view

**Body:**

At `v2026.11.0` (`2a4fd93`), `Round::replay` (`consensus/src/simplex/actors/voter/round.rs:806-845`) already panics on a replayed nullify and finalize for the same view. But two own notarizes with different proposals only reach `Slot::record_verified`, which logs a warning and ignores the second (`slot.rs:105-118`). Two own finalizes are not compared at all.

The voter never journals such a pair, so finding one means the journal is corrupt. Continuing could let the node act on the wrong proposal.

Would you accept a change that:
- keeps the first replayed own notarize and own finalize proposal per round;
- panics on a later own vote of the same kind with a different proposal;
- leaves certificates out of the comparison, so the Twins case in `slot.rs` is unaffected?

We carry this as a small local patch and would be glad to upstream it with tests.

### 4. QMDB proof verification without the runtime

**Title:** storage: verify `qmdb::current` proofs without `std` or `commonware-runtime`

**Body:**

At `v2026.11.0` (`2a4fd93`), the whole `qmdb` module sits in the `std`-gated scope (`storage/src/lib.rs:19-35`), and the `std` feature enables `commonware-runtime` (`storage/Cargo.toml:62-71`). On Windows, `runtime::storage::tokio` does not build (issue 2 above). So a light client that only needs to *verify* `current::ordered` `KeyValueProof` and `ExclusionProof` (`storage/src/qmdb/current/ordered/proof.rs:59-75`, `148-164`) cannot build there.

`bmt` and `merkle` are already available without `std` (`storage/src/lib.rs:130-137`). Verification needs only those, the codec, the operation encodings and the grafting arithmetic.

We build a self-verifying CLI wallet for home users, including on Windows, and currently ask Windows users to run it under WSL2.

Would you accept a change that moves the proof types and their `verify` functions, plus the operation encodings they hash, into a module available without `std`, leaving proof generation where it is? We are happy to help with the patch and the tests.
