# 0037: F6's plan, and the cache keeps the certified path

Date: 2026-12-13
Status: accepted (owner, 2026-12-13, on `docs/research/f6-memory-under-non-finalization.md`)

## Context
Open finding F6: nothing bounds a validator's memory while notarization runs ahead of finalization. The owner's target is under 16 GB however long finalization stalls, and the fix must bound memory rather than raise the ceiling. A certification cap is rejected because it can deadlock (decision 0034's addendum). The research report gives options O1–O6 with their costs and risks.

Before this decision, G1's cache held at most 32 executed states and evicted the newest block of a straight chain first. Past depth 32, every certification therefore executed d − 32 blocks again. That took 1.06 s at depth 64 with blocks near the cap, against a 1.5 s certification timeout. A node that misses the timeout nullifies the view and never votes to finalize it, so a deep enough stall could sustain itself (inferred, not reproduced).

## Decision
The owner's plan:
1. **O2 now,** one small PR after 2c2. G1's cache keeps the whole path from the committed block to the newest certified one. Off that path it keeps at most `MAX_EXECUTED` (32) states and evicts leaves, lowest height first, as before. A block on the path then executes alone, and a rebuild happens only after a restart or when the node certifies a block on another branch.
2. **For M2, a proposer-only empty-block rule.** An honest leader proposes an empty block when its height less its locally known finalized height exceeds K. This changes no format and no validity rule. K is proposed below and chosen by the owner.
3. **Before M5, the enforced rule (O1),** specs first: a `finalized_height` with its proof in blocks, and a validity rule that makes blocks past K empty.
4. **O3 and O4 as upstream issues now** (shared ancestor lists in CW's storage; bounded per-view state in Simplex). Kestrel patches them only if upstream declines.
5. **2d's simulation** runs a stall and checks that finalization recovers after it.

## Measured
Release build, from `rebuild_memory` and its ignored variants. "Held" is the heap the certified path keeps after a certification; "peak" is the most during it.

| Blocks above the committed one | Held | Peak |
| --- | --- | --- |
| 64 near the cap | 676 MB | 822 MB |
| 128 near the cap | 1.38 GB | 1.68 GB |
| 4,096 empty | 1.09 GB | 1.09 GB |
| 64 near the cap, then 1,024 empty | 755 MB | 888 MB |

So the store holds about 10.8 MB × K + 65 B × d² for K blocks near the cap at depth d. The two terms add up: the mixed row is within 1% of their sum.

## Proposed K (for the owner)
**K = 256 blocks**, 64 s at 250 ms blocks.
- **Content:** at most about 2.8 GB held and 3.4 GB at peak, from honest leaders' blocks near the cap.
- **Empty blocks past K:** 65 B × d², which reaches 4 GB near depth 7,850, about 33 minutes of stall. O3 removes this term.
- **Normal operation:** finality lags a few blocks, so a lag of 64 s is already a fault, and the rule never fires.
- **Limit:** the rule binds honest leaders only. Until O1, a Byzantine leader's blocks past K can still be full, so content grows with the share of views they lead.

## Alternatives considered
- **Keep every certified block's path:** with competing branches, that holds more than one path and gains nothing on a straight chain.
- **A larger fixed cache:** it only moves the depth at which the rebuild starts. That is the ceiling-raising the owner excluded.

## Consequences
- **Steady memory:** the store's steady memory during a stall equals what one rebuild held at its peak before. It stays unbounded until the empty-block rule (M2) and O3.
- **Rebuild-depth metrics** (decision 0034's addendum) now count only rebuilds after a restart or a branch switch.
