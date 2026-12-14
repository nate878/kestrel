# 0050: BV2 has no lower bound

Date: 2026-12-14
Status: accepted (owner, 2026-12-14: drop the 10 s-behind bound, keep BV1 and the 1 s-ahead wait; Patch 8 dropped as no longer needed)

## Context
- **The hang** (`docs/research/slow-rejoin-findings.md`, confirmed by run): in `m1_stall_restart_leaves_its_view`, member 6 is restarted 20 s into a finality stall and replays to view 91. Certifying that view calls `App::verify` on the block at height 91, by then 11.3 s old. BV2 kept the call pending forever, so the member voted in no later view until the stall ended.
- **What BV2's lower bound did.** In coded marshal, a fresh `verify` verdict reaches only the certification gate. The notarize vote follows the node's own shard check (consensus B1). So the bound never withheld a notarize vote. It only held back this node's certification and finalize vote, and that included a block that arrived late at an honest node.
- **The first fix**, #94's Patch 8 (`Application::verify_notarized`), skipped BV2 only where certification has no gate to reuse. A certification that claims a gate held by a fresh `verify` still waited on BV2 (Codex #94).

## Decision
- **BV2 keeps only its upper bound:** a block more than 1 s ahead of the clock stays pending until its time is within 1 s of the clock. It is checked on arrival and again before answering, with AP4's pause and AP5's gap, since the wall clock can step back (Codex #95 round 1).
- **No lower bound:** a block of any age is judged on BV1 (its time is at least 50 ms after its parent's) and AP2. Honest leaders stamp their own clock (BP1), so chain time returns to true time at the next honest block.
- **The guarantee:** certification of a block, through marshal's gate or its embedded-context path (both call `App::verify`), never waits on the block's age. It waits only on AP4, on AP5, and, for a block more than 1 s ahead, until the block's time is within 1 s of the clock: the upper bound the owner kept, which is not an age wait.
- **Patch 8 is not needed.** Without it, the stall-restart scenario certifies view 91 at the same point: 5.2 s after the restart, with its block 15.3 s old. It then votes in view 92 at 6.2 s. #94 is closed unmerged; its scenario and the probe's certification record move here. Upstream draft 7 is not needed.

## Alternatives considered
- **Patch 8 alone** (#94): a new Commonware diff, and it still left a gate-held certification waiting on BV2.
- **Keeping the bound and fixing only the recheck:** a block that arrived more than 10 s old would still hold certification.
- **A gate fallback in marshal:** a bigger patch, re-verification on the common path, and BV2 would protect nothing either.

## Consequences
- **Rules:** one bound deleted (BV2's lower bound, at both its checks), no patch added. Execution BV2 and the failure table change, as do wallet-trust J (certified times are bounded ahead of true time, not behind) and the design's transaction paragraph.
- **Wallet trust:** C3 needs certified times not to run ahead of true time. A lagging time only shortens an anchor's window.
- **Transaction expiry (V2), for the owner:** V2's 10 minutes are chain time, measured against the including block's timestamp. A faulty leader can now date its block anywhere from 50 ms after its parent up to 1 s ahead of its verifiers' clocks. Its block can therefore include a payment whose 10 minutes have passed in true time, by up to the lag of its parent's timestamp. That is under a view in normal running. The lag grows after a run of nullified views, and across consecutive backdated blocks, until an honest leader's block. The old bound limited each verifier's acceptance to blocks within 10 s of its own clock, though it held back only certification (consensus B1). A nonce still stops a replay.
- **Not changed:** the slow catch-up during a stall (accepted for M1; 6f adds the scenario where it matters).
