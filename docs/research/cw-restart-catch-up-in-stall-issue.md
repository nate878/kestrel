# Upstream issue draft: a validator restarted during a finalization stall catches up slowly

For the owner to file on `commonwarexyz/monorepo`, once the items under "Before filing" are done.

**Status (2026-12-14): do not file.** The slow-rejoin investigation (`docs/research/slow-rejoin-findings.md`) puts the "one view every 3.4 s" below down to Kestrel's Patch 3: one L3 cycle per view (the 1 s leader timeout, the 2 s retry, then the fetch), measured on 2d3's stand-in application. With the real node (6e), a member restarted during a stall does not advance at all until the stall ends. That is Kestrel's, and is still to be explained. Found by M1 PR 2d3's stall-and-recover run (`sim/src/scenarios/m1_stall_recover.rs`, #68).

**Before filing:**
- Reproduce on stock CW, without Kestrel's vendored consensus patches (`docs/spec/consensus.md`), in CW's own coding harness (`marshal/mocks/harness.rs`).
- Find where the restarted validator spends its time per view: certificate fetches, block backfill, or shard reconstruction. Until then the cause is unknown, and the text below says only what was measured.
- Search upstream issues and PRs for a match.

---

**Title:** consensus: a validator restarted while finalization is stalled advances about one view every few seconds, and takes over a minute to catch up after finalization resumes

**Body:**

Version: v2026.11.0 (`2a4fd93`), coding marshal (`marshal::coding`) with Simplex, in the deterministic runtime's simulated network.

**Setup.** n = 7, equal weights, about 3 views a second when healthy. After one healthy minute, every finalize vote is dropped, so views keep notarizing and nothing finalizes. One minute into the stall, one validator is killed and restarted 10 s later from its storage. The filter lifts after 2 or 5 minutes.

**What happens.**
- **During the stall:** the restarted validator advances about one view every 3.4 s, against about 1.7 a second for the others, so it falls further behind.
  - 2-minute stall: it was at view 380 when the filter lifted, the others at 469.
  - 5-minute stall: 536 against 950.
- **After the lift:** the six that stayed up finalize within 2 s. The restarted validator's first finalized block arrives only after it catches up:
  - 22 s after the lift for the 2-minute stall;
  - 72 s for the 5-minute stall;
  - in the 5-minute case it committed nothing for the first 60 s.
- **Application:** it does no work beyond marshal's delivery. The same run with the application's certification removed shows the same lag.

**Expected.** A restarted validator catches up at about the rate its peers' certificates and blocks can be fetched, not about one view per 3.4 s. And once finalization resumes, it can jump to the latest finalization instead of walking every notarized view in between.

**Why it matters.** A long stall is when an operator is most likely to restart a node, and the restarted node then adds nothing to the quorum until well after the stall ends.
