# 0034: Unfinalized blocks live in marshal's cache, not in Kestrel's WAL

Date: 2026-12-12
Status: accepted (owner, 2026-12-12, on PR #50: "no new mechanism; adopt Commonware's design")

## Context
Storage G1 wrote every certified block to Kestrel's WAL and capped the WAL at 32 blocks above the committed height. Every block a node verifies is certified, notarized or not, so 32 proposals timing out at one height would fill every honest WAL. After that, no node could certify a new proposal, and no block could finalize to free space (execution spec O-E3). Codex round 4 showed that reclaiming entries inside Kestrel is unsafe unless it tracks consensus's own state.

The owner's decision: no new mechanism. Adopt how Commonware's marshal and alto store unfinalized blocks at the pin. Vote safety stays in the vote journal, and unfinalized blocks need not be durable when they can be fetched again.

## What Commonware does at the pin (v2026.11.0, `2a4fd93`; line numbers are the vendored consensus copy's)
- **Marshal persists the candidate block itself.** Coded marshal starts a durable store of each candidate block while the application verifies it. It resolves the finalize gate only when the block is both valid and durable (`marshal/coding/marshaled.rs:415-422`, `499-507`). For a node's own proposal, the gate resolves once marshal has persisted the staged block (`marshal/application/gates.rs:224-255`).
- **The cache is pruned by view only after finalization.** Verified and notarized blocks sit in per-epoch prunable archives indexed by view (`marshal/core/cache.rs:51-79`). Certified blocks, including ancestors fetched during optimistic verification, sit in a height-indexed one (`cache.rs:62-65`). Marshal prunes the view archives only below `view_retention` views before the *previously* witnessed finalization round. It does so only once the application has processed that finalization's height (`marshal/core/actor.rs:2658-2667`). The height-indexed archive is pruned only below a durable floor (`actor.rs:2740-2752`), not by ordinary pruning.
- **No finalize vote at or below the last finalized view.** The voter constructs none there (`simplex/actors/voter/state.rs:774-778`).
- **Ancestors are fetched again.** Verification receives an ancestry stream that marshal serves from its cache or from peers (`marshaled.rs:465-469`).
- **Votes are journaled.** Simplex syncs its vote journal before any vote leaves (`simplex/actors/voter/actor.rs:1025-1029`).
- **Alto** (commit `5988e17`, built on Commonware 2026.9.0) keeps nothing on the application side for unfinalized blocks:
  - its `verify` is stateless;
  - its reporter acknowledges finalized blocks;
  - unfinalized blocks exist only in marshal's cache (`chain/src/application.rs:104-165`, `chain/src/engine.rs:283-296`);
  - it also never rejects on the local clock and waits out skew instead (`application.rs:126-137`), as execution BV2 does.

## Decision
- **Certification (storage G1):** Kestrel executes and validates the block in memory. The block's durability before the finalize vote is marshal's, by the gate above. Kestrel writes nothing durable at certification.
- **Executed states:** a speculative executed state is a memory cache that Kestrel may evict at any time. A verification whose parent state was evicted, or lost in a restart, executes the parent chain again from the committed tip. It uses blocks from marshal's ancestry stream.
- **The WAL:** it holds only the finalized block being committed. G2 writes and syncs h's entry before the boundary record, so a certified block still reaches the WAL before any state is published (root `CLAUDE.md`, Finalizing). The kind-1 synced entry (Y5) is unchanged.
- **Restart (G4):** recovery redoes at most h's commit. It replays no speculative blocks, and marshal delivers the finalized blocks above h again (G5).

### The four constraints (execution spec O-E3)
The guarantees below are for live ancestry: blocks above the last finalized view. A block on a fork below it can never be finalized, and the voter sends no finalize vote there (`state.rs:774-778`). Recovery has three separate parts:
- Kestrel's WAL replays at most one commit (G4);
- marshal recovers its own cache and delivery cursor;
- Simplex recovers votes and certifications from its journal.

1. **Never drop a block whose finalize vote may still leave.** The durable copy a finalize vote rests on is marshal's. The gate waits for it (`marshaled.rs:499-507`, `gates.rs:224-255`). Marshal keeps it at least until a later finalization has been witnessed and processed, and prunes only `view_retention` views behind the one before (`actor.rs:2658-2667`). By then the voter will not finalize at or below that view (`state.rs:774-778`). Kestrel evicts only memory. A vote already released was journaled first (`voter/actor.rs:1025-1029`).
2. **Never drop a parent of a retained block.** Kestrel retains no durable unfinalized blocks, so G4 never meets a broken WAL lineage. The WAL's only block's parent is the committed block, since G2 commits in parent order. In memory, a child whose ancestors' states are missing gets them executed again from blocks marshal serves (`marshaled.rs:465-469`; execution AP5). Live ancestry sits above the last processed finalization, which marshal has not pruned. View pruning can leave a stale fork's child without its parent, and such a child is never needed.
3. **Crash-safe reclamation.** Kestrel reclaims only memory, plus WAL entries below the committed height, as G2 step 5 already does. Its removal of an uncommitted entry at h + 1 is checked and synced before anything is appended (G4 step 5). Marshal's pruning is Commonware's own.
4. **Bounded bytes and replay, and progress.**
   - **Kestrel's durable bytes for unfinalized blocks:** none. The WAL's payload is the entries at h − 1 and h, at most 4 MiB, and briefly h + 1 during a commit or recovery, at most 6 MiB.
   - **Memory:** at most 32 cached executed states. While a verification executes a chain again, it also holds one layer per height above this node's committed block. That depth includes how far this node's commits lag the committee's finalizations, so a lagging node rebuilds more.
   - **Replay:** Kestrel's own restart redoes at most one commit. Bytes and replay for the whole stack, including marshal's cache and the vote journal, are Commonware's and unverified here.
   - **Progress:** no Kestrel bound refuses or delays certification for space, so the halt in O-E3 cannot occur. Liveness is Simplex's own.
   - **Residual:** unfinalized depth, and so the transient layers, is bounded only by how long finalization stalls. Simplex sets no limit on views past finalization (`simplex/config.rs:161-263`). Marshal's cache also grows during a stall, and it stores candidates before validating them (`marshaled.rs:415-422`), so not all of its bytes carry honest votes. Its height-indexed part is pruned only below a floor, so it can keep data after finality resumes. A bound on the whole cache is unverified at the pin. This is Commonware's own exposure, unchanged by Kestrel.

### Pruning and the finalize vote's release
Marshal witnesses finalizations from its resolver independently of the voter (`marshal/core/actor.rs:1755-1760`). The voter checks its own finalized view when it builds a finalize vote (`state.rs:774-778`), then waits for its journal sync before release (`voter/actor.rs:1025-1029`). So marshal could prune a block between those two steps. Every block that pruning can remove is one of two kinds:
- **Finalized:** a finalized block at or below marshal's processed height. Marshal dispatches only archived blocks (`actor.rs:584-586`), and prunes only after the finalization's height is processed (`actor.rs:2658-2660`). So the block is in marshal's finalized archive, and Kestrel has committed it.
- **Never finalizable:** a block below a finalized view that is not on the finalized chain. By Simplex's safety it can never be finalized, so a finalize vote for it is never among a finalization's signers.

B3 is about a finalization's signers holding the block, so neither kind breaks it. Sim scenario `finalize_release_during_marshal_prune` holds a finalize release in its journal sync while marshal catches up and prunes. It checks that every finalization's signers held the block, in marshal's cache or its finalized archive. If B3's per-release harness check fires there on a never-finalizable block, that is reported to the owner before B3's test changes.

No Commonware patch is needed.

## Alternatives considered
- **Per-height replacement in Kestrel's WAL:** unsafe (Codex round 4), and a new mechanism.
- **Writing the WAL from Commonware's `certify` only:** coded marshal passes the application only the context and the ancestry (`marshaled.rs:470-477`), not which call it is serving, so it needs a Commonware patch.
- **Keeping the 32-block refusal:** it can halt the chain.

## Consequences
- **Storage spec:** G1, G2, G4, G5, the Limits table and the failure table change.
- **Storage format:** the WAL's contents change, which changes the configuration ID. M1 starts from a fresh genesis anyway.
- **PR 2:** it changes S4's `Store::certify` to write nothing durable and moves the WAL write into the commit. `Store::open` stops taking finalizations from consensus (G4 step 6), and G5 accepts duplicates across marshal's acknowledgement window.
- **The design:** its WAL lines and clock pause are aligned with this decision and decision 0033.
- **Consensus B3:** unchanged. Its harness already reads marshal's cache as the coded stack's block store.
