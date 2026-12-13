# Upstream issue draft: Simplex keeps every view above the last finalization in memory

For the owner to file on `commonwarexyz/monorepo`. This is F6's option O4 (decision 0037; `docs/research/f6-memory-under-non-finalization.md`). Kestrel patches it only if upstream declines. No similar issue or PR was found on 2026-12-13 (searches: `view_retention memory`, `memory finalization stall`, `unbounded views finalized`).

---

**Title:** consensus/simplex: memory grows without bound while views notarize but do not finalize

**Body:**

Version: v2026.11.0 (`2a4fd93`). The code is unchanged in these respects on `main` (`c0a2c46`, 2026-12-12).

**What happens.** Simplex prunes only below the last finalization:
- the viewport's floor is `finalized − view_retention` (`consensus/src/simplex/mod.rs:845-847`);
- the voter keeps every view at or above it (`actors/voter/state.rs:1475-1485`, `prune`), and so does the batcher (`actors/batcher/actor.rs:720-726`).

Nothing bounds the views above the floor. Each kept view holds:
- its votes, in the batcher round's `VoteTracker`: notarize votes from every participant and any nullify and finalize votes;
- its certificates, in the voter's round.

So while views keep notarizing but none finalizes, memory grows with every view.

**When it happens.** Notarization needs any 2f + 1 participants. Finalization after it needs enough of those who notarized to also vote finalize. Some cases where views keep notarizing without finalizing:
- f participants withhold finalize votes while one honest participant is offline. That is f + 1 faults, outside the liveness guarantee, but safety holds and the chain keeps notarizing. Withholding a finalize vote is not attributable.
- More than f participants time out on certification after voting notarize, view after view, for example because the application's certification is slow.

**Measurement.** In a deterministic simulation with n = 7 and finalize votes dropped for 3 minutes, the process grew from 325 MiB to 1,893 MiB. All seven participants share the process, with in-memory journals, and the stall cost about 1.1 MB per view against 0.6 MB per healthy view. Signatures are 2,484 bytes, an ML-DSA-44 and Ed25519 composite. At n = 127 with such signatures, we estimate about 1 MB per view per participant: 16 GB after about an hour at 4 views a second.

**Expected.** Memory stays bounded however long finalization stalls, without changing what the protocol decides.

**Possible directions** (for discussion: some kept votes may matter for fault reporting or for nullify and finalize gating):
1. Once a view has a notarization or nullification certificate, drop that kind of individual vote. Keep only what later steps of the protocol need.
2. Keep a bounded window of views above the last finalization in memory, and read older notarized views back from the journal when they are needed.
