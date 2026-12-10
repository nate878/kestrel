# 0022: Stake weighting by committee shape, the stalled-view fetch, and a vendored Commonware crate

Date: 2026-12-09
Status: accepted by the owner on 2026-12-09 (consensus spec O-C1 to O-C3); takes effect when the spec pull request merges

## Context

The design describes Patch 1 as changing every place where Commonware counts validators: vote readiness, certificate assembly, verification and the skip gate. Reading the pinned code (`2a4fd93`) for the consensus spec showed:
- Commonware hard-codes seat counts (`N3f1`) in two batcher sites, the skip gate and the coded block threshold (`minimum_shards` = f + 1), and its certificate assembly path `expect`s success after a count quorum (`actors/batcher/verifier.rs:216-220`). A weighted scheme alone would make that `expect` panic whenever 2f + 1 light members sign below Q.
- The design already caps voting power: the f largest weights must sum to less than one-third of W, with n ≥ 3f + 1, and launch sizes are 4, 7, 10 or 13.
- When n = 3f + 1 and that cap holds, a set reaches weight Q exactly when it has 2f + 1 seats, any Byzantine set has at most f seats, and every quorum holds f + 1 honest seats (consensus spec W3, security argument). Without n = 3f + 1 the last statement fails, so even a fully weighted patch would need a committee-shape rule for block reconstruction.
- Without routine certificate broadcasts (Patch 3), nothing in Commonware asks for the node's current view. The resolver would serve the right certificate (`produce`), but no request reaches it:
  - its background scan stops below the highest certificate the node holds;
  - its ancestry requests come only from proposals the node holds;
  - votes beyond the admission window are dropped.

  A node stuck in its current view while a quorum of others keeps finalizing has no way out: after a crash and restart, a reconnect, a late join, or a Byzantine vote that reached only some nodes. The nullify retry's entry certificate helps only when the nodes ahead are stalled too.
- Patches 3 and 4 change Commonware source, so some fork is needed.

## Decision

- **Patch 1 by committee shape.** Consensus accepts a committee only if n = 3f + 1 (4 ≤ n ≤ 127), keys are unique and sorted, weights are at least 1, W fits a u64, and 3 × top-f weight < W (spec W1). Every acceptance check weighs signers against Q = ⌊2W/3⌋ + 1 (Patch 2's verifier, spec V5), so safety rests on weights for any committee a verifier sees. Commonware's count-based sites stay as shipped, because under W1 they decide exactly as weights would (spec W3, W5), proved by hand, by the Quint model and by an exhaustive unit test.
- **Stalled-view fetch (Patch 3).** On each nullify retry for its current view v, the voter sends the resolver a `Stalled { view: v }` message. The resolver keeps at most one stalled-view ask per node: a new one replaces the old, and each closes on a covering nullification or the next finalization. The wire key and the responder are unchanged. Peers answer with `produce` as shipped: a finalization, the certified notarization, a covering nullification or their floor. The first version reused the ancestry request with no resolver change. Codex round 1 required a global bound, and ancestry asks cannot be told apart or replaced, so a small resolver change (a message, an ask variant and its handler) carries the bound. This replaces the design's push of certified tips on join or reconnect with a pull that costs nothing while the chain is healthy. The owner asked first whether the shipped resolver already covers this; it does not (consensus spec L3), so this is the smallest addition, flagged as a new mechanism.
- **Vendored crate.** `commonware-consensus` 2026.11.0 is carried in `vendor/commonware-consensus/` with one patch file per patch, used through `[patch.crates-io]`. CI rebuilds the tree from the published crate and the patch files and requires an exact match. No other Commonware crate is patched.

## Alternatives considered

- **Patch every count site to weights:** the design's wording. It touches the batcher's readiness logic, the skip gate and the coding threshold (the design's highest-rated risk), still needs a committee-shape rule for reconstruction, and changes no decision at the launch sizes.
- **Add weight methods to Commonware's `certificate::Scheme` trait:** upstreamable, but it forks `commonware-cryptography` too, only to change decisions that W1 already makes equal.
- **Rely on the shipped resolver and the nullify retry's entry certificate alone:** checked against the pinned code. It leaves a restarted, reconnected or late node behind forever whenever the others hold a quorum without it.
- **Extend the resolver's background scan to the current view:** works, but it changes resolver state and scan rules that Commonware documents in detail. The `Stalled` ask reuses the existing fetch, answer and retirement paths and adds only the bound.
- **Push certified tips when a peer connects:** needs a connection hook Commonware's p2p does not expose to the engine, and does not cover a node stuck behind selective Byzantine delivery while connected.
- **Keep broadcasting finalizations only:** covers most stalls but costs one certificate per block per peer, about half the bandwidth Patch 3 exists to save.
- **A Git fork of the Commonware repository:** larger to review and harder to show that nothing else changed.

## Consequences

- Patch 1 changes no Commonware file. The fork touches the voter's broadcast phase and retry (Patch 3), a small part of the resolver (Patch 3's stalled ask) and replay (Patch 4).
- Committee sizes must be 3f + 1. The staking spec (M3) must produce effective weights that meet the cap; if too few seats qualify, the previous committee stays, as the design already says.
- Under the cap, weights at n = 3f + 1 are close to equal (at n = 7, the two heaviest members hold under one-third), so stake mostly sets rewards and who is seated rather than quorum outcomes. This is the design's cap working as intended.
- Revisit if the owner wants committee sizes other than 3f + 1, or a cap looser than one-third for the top f; either needs the weighted batcher, skip-gate and reconstruction patches.
- A node left behind now recovers eventually, under the resolver and certification assumptions stated in spec L3. No time bound is claimed; T11 measures recovery latency.
