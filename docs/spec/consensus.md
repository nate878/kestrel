# Consensus

Commonware is pinned at release v2026.11.0, commit `2a4fd93` (published crates `commonware-*` 2026.11.0); no Kestrel patches yet.

## Patches

None yet. Patches 1–3 (stake weighting, post-quantum votes, local certificates) are specified in S1. The signer spec adds no patch: Commonware's journal recovery is used as pinned (decision 0004).

## Requirements carried from the signer spec

- **Deterministic votes.** Patch 2's vote scheme signs deterministically (FIPS 204 deterministic ML-DSA; Ed25519). A retry, which Commonware re-signs (`consensus/src/simplex/actors/voter/state.rs:545-566`), must produce identical bytes, as Commonware requires (`consensus/src/simplex/config.rs:158-160`). Decision 0003.
- **Equivocation by message.** Evidence is two different signed messages for the same role, epoch and view, never two encodings of one message. Check Commonware's encoded-vote comparison (`config.rs:158-160`) against this rule. The verifier rejects non-canonical encodings of both halves and of public keys; `ed25519-consensus` (ZIP-215) alone accepts some. Decision 0003.
- **No proposer signature.** A leader commits only through its notarize vote. Commonware may send a different payload for the same round after a crash (`consensus/src/simplex/mod.rs:886-891`). Decision 0002.
- **One partition per epoch.** The voter partition is `voter-<chain_id prefix>-<epoch>` (`config.rs:208-212`). The runtime keeps `catch_panics` false so a voter panic stops the node (`runtime/src/tokio/runtime.rs:183`).

## Upstream issue draft (Commonware)

**Title:** segmented journal recovery cannot tell a torn in-flight write from loss of synced data

**Body:**

At `v2026.11.0` (`2a4fd93`), `journal::segmented::variable` recovery treats any page checksum failure as a torn write. It truncates the section at the first invalid page, even when later pages in the section are valid, and recovery succeeds with only a `warn!` (`storage/src/journal/segmented/variable.rs:405-407`, `660-737`). The test `test_segmented_variable_replay_repairs_torn_interior_page_when_reached` (`variable.rs:2311-2370`) shows this: it syncs 15 items, corrupts interior page 1, and replay returns items 0–6, truncates, and `finish()` returns Ok.

This matches the paged-blob crash model ("a crash during an in-flight fsync can lose an interior page while later pages persist", `runtime/src/utils/buffer/paged/mod.rs:150-152`). However, it also silently drops items that were durable before the last sync, for example after bit rot or a filesystem error.

For the Simplex voter this matters, because each section is a view and synced items include the node's own votes (`consensus/src/simplex/actors/voter/actor.rs:313-362`). If a synced vote is truncated and the view is still active after restart, the node can sign a conflicting vote. The voter cannot see that a repair happened.

A simple tail-only rule does not work. The voter writes sections other than the newest, for example certification results for earlier views (`actor.rs:646-666`), so a crash can legitimately tear a non-newest section.

**Possible directions:**
1. Record a durable synced length per section, so recovery can refuse to truncate below it.
2. Have `Recovery` report which sections it repaired, so the voter can refuse more than one. Each voter iteration writes at most one section before syncing (`actor.rs:331-334`).
3. Document the gap as a property of the journal.

We are happy to help with a patch for whichever direction you prefer.
