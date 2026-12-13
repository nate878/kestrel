# 0034: Unfinalized blocks live in marshal's cache, not in Kestrel's WAL

Date: 2026-12-12
Status: accepted (owner, 2026-12-12, on PR #50: "no new mechanism; adopt Commonware's design")

## Context
Storage G1 wrote every certified block to Kestrel's WAL and capped the WAL at 32 blocks above the committed height. Every block a node verifies is certified, notarized or not, so 32 proposals timing out at one height would fill every honest WAL. After that, no node could certify a new proposal, and no block could finalize to free space (execution spec O-E3). Codex round 4 showed that reclaiming entries inside Kestrel is unsafe unless it tracks consensus's own state.

The owner's decision: no new mechanism. Adopt how Commonware's marshal and alto store unfinalized blocks at the pin. Vote safety stays in the vote journal, and unfinalized blocks need not be durable when they can be fetched again.

## What Commonware does at the pin (v2026.11.0, `2a4fd93`; line numbers are the vendored consensus copy's)
- **Marshal persists the candidate block itself.** Coded marshal starts a durable store of each candidate block while the application verifies it. It resolves the finalize gate only when the block is both valid and durable (`marshal/coding/marshaled.rs:415-422`, `499-507`). For a node's own proposal, the gate resolves once marshal has persisted the staged block (`marshal/application/gates.rs:224-255`).
- **The cache is pruned by view only after finalization.** Verified and notarized blocks sit in per-epoch prunable archives indexed by view (`marshal/core/cache.rs:51-79`). Certified blocks, including ancestors fetched during optimistic verification, sit in a height-indexed one (`cache.rs:62-65`). Marshal prunes the view archives only below `view_retention` views before the *previously* witnessed finalization round. It does so only once the application has processed that finalization's height (`marshal/core/actor.rs:2658-2667`). The height-indexed archive is pruned only below a durable floor (`actor.rs:2740-2752`), not by ordinary pruning.
- **Certification from the embedded context:** Commonware passes the block's own context, resting on the notarization's 2f + 1 voters, at least f + 1 of them honest and checking it live (`marshaled.rs:521-525`). The inferred re-proposal shortcut applies only at an epoch boundary (`marshaled.rs:569-592`), and M1 has one epoch.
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
- **The WAL:** it holds only the finalized block being committed. G2 writes and syncs h's entry before the boundary record, so a certified block still reaches the WAL before any state is published (root `CLAUDE.md`, Finalizing). The kind-1 synced entry (Y5) gains X's verified finalization.
- **Restart (G4):** recovery redoes at most h's commit. It replays no speculative blocks, and marshal delivers the finalized blocks above h again (G5).

### The four constraints (execution spec O-E3)
The guarantees below are for live ancestry: blocks above the last finalized view. A block on a fork below it can never be finalized, and the voter sends no finalize vote there (`state.rs:774-778`). Recovery has three separate parts:
- Kestrel's WAL replays at most one commit (G4);
- marshal recovers its own cache and delivery cursor;
- Simplex recovers votes and certifications from its journal.

1. **Never drop a block whose finalize vote may still leave.** The durable copy a finalize vote rests on is marshal's. The gate waits for it (`marshaled.rs:499-507`, `gates.rs:224-255`). Marshal prunes a view only behind a processed finalization, so a pruned view's block is in its finalized archive or can never be finalized (Pruning and the finalize vote). Kestrel evicts only memory. A vote already released was journaled first (`voter/actor.rs:1025-1029`).
2. **Never drop a parent of a retained block.** Kestrel retains no durable unfinalized blocks, so G4 never meets a broken WAL lineage. The WAL's only block's parent is the committed block, since G2 commits in parent order. In memory, a child whose ancestors' states are missing gets them executed again from blocks marshal serves (`marshaled.rs:465-469`; execution AP5). Live ancestry sits above the last processed finalization, which marshal has not pruned. So the constraint holds for live ancestry down to its finalized anchor, not for every retained block. View pruning can leave a stale fork's retained child without its parent, and such a child is never executed.
3. **Crash-safe reclamation.** Kestrel reclaims only memory, plus WAL entries below the committed height, as G2 step 5 already does. Its removal of an uncommitted entry at h + 1 is checked and synced before anything is appended (G4 step 5). Marshal's pruning is Commonware's own.
4. **Bounded bytes and replay, and progress.**
   - **Kestrel's durable bytes for unfinalized blocks:** none. The WAL's payload is the entries at h − 1 and h, at most 4 MiB, and briefly h + 1 during a commit or recovery, at most 6 MiB.
   - **Memory:** at most 32 cached executed states. While a verification executes a chain again, it also holds one layer per height above this node's committed block. Execution AP5 stops rebuilding while that block is more than 64 heights below marshal's latest finalized block.
   - **Replay:** Kestrel's own restart redoes at most one commit. Bytes and replay for the whole stack, including marshal's cache and the vote journal, are Commonware's and unverified here.
   - **Progress:** no Kestrel bound refuses or delays certification for space, so the halt in O-E3 cannot occur. Liveness is Simplex's own.
   - **Residual:** the committee's unfinalized depth is the height gap between the newest certified block and the last finalized one, which nothing at the pin bounds. A node's rebuild depth adds its own commit lag. Active rebuilds have no established bound. Simplex sets no limit on views past finalization (`simplex/config.rs:161-263`). Marshal's cache also grows during a stall, and it stores candidates before validating them (`marshaled.rs:415-422`), so not all of its bytes carry honest votes. Its height-indexed part is pruned only below a floor, so it can keep data after finality resumes. A bound on the whole cache is unverified at the pin. This is Commonware's own exposure, unchanged by Kestrel.

### Pruning and the finalize vote
The owner's reading of marshal, verified at the pin on 2026-12-12:
- **The gate:** marshal resolves the finalize gate only once the block is valid and durable (`marshaled.rs:499-507`; for a node's own proposal, `gates.rs:224-255`).
- **View pruning:** `prune_by_view` has one call, in `witness_round` (`actor.rs:2650-2667`), which returns unless the witnessed height is processed. It prunes views more than `view_retention` behind the *previously* witnessed round, whose block is synced and processed. A candidate written below that floor stores nothing. At the pin its handle still reports success (`actor.rs:1315-1320`); consensus Patch 6 makes it report failure, so certification never succeeds for it (Codex round 12, owner, 2026-12-12).
- **So:** a pruned view's block is either on the finalized chain at or below a processed height, and so durable in `finalized_blocks` (marshal dispatches only archived blocks, `actor.rs:584-586`) or already finalized and pruned by height retention, or off it and never finalizable, by Simplex's safety with at most f faulty.
- **State-sync floor:** installing X also prunes by height below X (`actor.rs:2740-2752`). Blocks below X are already finalized, and the voter starts at X's finalization (execution AP6), so it builds no finalize vote below X (`state.rs:774-778`).
- **B3's check:** at certification, as B3 states: the block is executed and in marshal's cache or finalized archive, which Patch 6 makes true for every successful certification. A check at each release would also flag a losing fork pruned after certification, which can never be finalized (owner, 2026-12-12).
- **Restart floor:** marshal keeps the newest finalization at or below its processed height (`mailbox.rs:1050-1063`, `actor.rs:2740-2745`). A torn sync can keep a block without its finalization (`actor.rs:2142-2145`), and Simplex then starts from an older one, never rolling back below a journaled one (`voter/actor.rs:1135-1145`). Marshal takes X's finalization as `Start::Floor`, and its durable progress supersedes it on later starts (`marshal/config.rs:16-27`).

No acknowledgement hold or startup wait is needed, and the ordering rules of Codex rounds 7–10 are removed. The one Commonware change is Patch 6.

Residuals, both tested in PR 8 (`m1_state_sync`, owner, 2026-12-12):
- If peers have pruned X's block before marshal fetches it at a handover start, the node waits, and the operator syncs to a newer X.
- A kind-1 finalization that names a block other than X's header must halt the node.

## Alternatives considered
- **Per-height replacement in Kestrel's WAL:** unsafe (Codex round 4), and a new mechanism.
- **Writing the WAL from Commonware's `certify` only:** coded marshal passes the application only the context and the ancestry (`marshaled.rs:470-477`), not which call it is serving, so it needs a Commonware patch.
- **Keeping the 32-block refusal:** it can halt the chain.

## Consequences
- **Storage spec:** G1, G2, G4, G5, the Limits table and the failure table change.
- **Storage format:** the WAL's contents change, which changes the configuration ID. M1 starts from a fresh genesis anyway.
- **PR 2:** it changes S4's `Store::certify` to write nothing durable and moves the WAL write into the commit. `Store::open` stops taking finalizations from consensus (G4 step 6), and G5 accepts duplicates across marshal's acknowledgement window.
- **The design:** its WAL lines and clock pause are aligned with this decision and decision 0033.
- **Consensus B3:** unchanged. Its harness checks at certification, against marshal's cache or finalized archive. Patch 6 (consensus D1) makes a skipped write fail certification.

## Addendum, 2026-12-13 (owner): rebuild depth is set by notarizations, not by attacker input

The owner kept §4's residual, with no cap on a rebuild's depth, and asked for it to be verified at the pin. Every ancestor a rebuild executes again, above the last finalized block, carries a quorum's notarization:
- **Verification needs a certified or finalized parent.** Under consensus O-C6 (rotating terms of one view, no optimistic views), `issuance_floor` returns `None` for every view (`simplex/mod.rs:803-811`). So `parent_payload` resolves the parent through `explicit_ancestry_payload` only: a certified or finalized round (`voter/state.rs:1534-1539`, `1504-1511`, `1798-1815`).
- **A certified round is notarized.** Certification candidates are notarized rounds (`voter/state.rs:1355-1366`), and recording a certification expects the round's notarization (`voter/state.rs:1438-1447`).
- **The same holds at certification.** A term-start proposal, which is every proposal under O-C6, needs no certified parent of its own at certification only because its notarization includes an honest vote, which was cast after verifying on explicitly certified ancestry (`voter/state.rs:1867-1870`, `1876-1890`).
- **Marshal ties the block to that parent.** Before the application verifies a block, the coded marshal fetches the parent by consensus's parent commitment and requires `block.parent() == parent.digest()` (`marshal/coding/validation.rs:88-99`, called at `marshal/coding/marshaled.rs:442-463`). So the header's parent digest, which the rebuild walks, is that notarized block.

So a rebuild walks a chain of notarized blocks, one per view at most, since two notarizations in one view need equivocating stake above the faulty bound. Its depth is at most the number of notarized views since the committed block. Faulty validators alone cannot add one: each needs votes from more than two-thirds of the stake. The depth grows only while the committee notarizes without finalizing, which Simplex's liveness ends after the network stabilizes.

The store records each rebuild's depth: a gauge of the deepest, and a counter and an error-level log for any deeper than the 32-state cache.

**Measured (2026-12-13).**
- **Depth.** Sim scenario `m1_rebuild_depth`: n = 7, with every finalize vote dropped for 3 minutes after a healthy minute. The peak was 1,381 certified blocks above a member's last finalization, every one of them notarized, at the sim's 7.7 views a second. At the 250 ms target that rate is about 240 blocks a minute.
- **Heap per block executed again.** `kestrel-execution`'s `rebuild_memory_grows_with_depth` measured 9.5 KB for an ordinary test block and 12.4 MiB for a block at the WAL entry's cap. Growth is linear: 184 MiB at depth 16 and 381 MiB at depth 32 for capped blocks. Certifying at depth d holds every layer from the committed block up, since CW stages a batch only on held ancestors. So it needs d times that, whatever the cache size.
- **Rebuilt again for every block.** The cache can drop only leaves, so on a straight chain it keeps the 32 blocks above the committed one and drops each newer block once certified. Past depth 32, every certification executes blocks 33 … d − 1 again.

So 3 minutes without finalization at the sim's rate, with capped blocks, puts a certification near 17 GB of heap; at the 250 ms target, near 9 GB. The owner decides whether to keep no cap (STATUS).
