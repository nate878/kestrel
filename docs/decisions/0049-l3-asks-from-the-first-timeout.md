# 0049: L3 asks from the first timeout in a view

Date: 2026-12-14
Status: accepted (owner, 2026-12-14: option 1 of `docs/research/slow-rejoin-findings.md`)

## Context
- **The trap.** A member that starts after its view's leader has voted cannot verify that view's notarize or finalize votes. CW's batcher verifies them only once the leader's proposal is known, or from an already verified quorum (`simplex/actors/batcher/verifier.rs:541-545`, `601-605`).
- **Later views don't help.** With term length 1, only the current view's leader is stamped (`batcher/actor.rs:322-330`). So votes for later views cannot be verified until the member enters them.
- **Stock CW** gets such a member out through its peers' certificate broadcast, which Patch 3's L1 removed.
- **L3, as it was,** asked only on the nullify retry: about 3 s after entering the view, with the 1 s leader timeout and the 2 s retry. A member that started late first voted 3.6–6.6 s after its start (PR #92's probes).

## Decision
- **The voter sends `Stalled { view: v }` on every timeout in v, the first included.**
  - The change moves one call in `voter::timeout` above the first attempt's return (Patch 3).
  - Everything else in L3 is unchanged: one stalled ask per node, retirement, coalescing, the counter.
- **Measured** (`m1_staggered_start`, seed `0x5a03`): the member that starts 400 ms late first finalizes at 1.15 s (was 3.09 s) and first votes at 1.52 s (was 3.62 s). The scenario's bar is 3 s.
- **L3's rationale is corrected:** a node a little behind buffers votes up to v + 3, but cannot assemble a view's certificates without that view's leader vote.

## Alternatives considered
- **Option 2, an ask right after any view entered through an L3 reply:** about 1.2 s, but it needs a cap on chained asks.
- **Option 3, bringing back the finalization broadcast:** 211 KB per certificate per recipient at n = 127. That is the bandwidth L1 saves.

## Consequences
- **Rules:** none added; L3's trigger is widened.
- **Cost:** a node now asks at its first leader timeout too, for example when a leader is offline. That is at most one ask per node per view entered, within L3's existing bound of one open stalled ask, and the resolver ignores a repeated view.
