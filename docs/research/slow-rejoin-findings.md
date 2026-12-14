# Slow rejoin: findings (STATUS 6e handoff, owner item (a) on #91)

Date: 2026-12-14. Pinned CW `2a4fd93` with Kestrel's patches (`vendor/commonware-consensus`). Every run below is `kestrel-sim` on the deterministic runtime: n = 7, equal stake, healthy home links, idle, the real node (6e).

## Summary

- **The cause is Kestrel's: Patch 3 (consensus L1 and L3). It is not Commonware's.**
- A member that starts after its view's leader has sent the notarize vote cannot verify that view's votes. CW's batcher waits for the leader's proposal.
- Stock CW then gets the member out through its peers' certificate broadcast. L1 removed that broadcast. The only way out left is L3, which asks first on the nullify retry: about 3 s after the member enters the view.
- L3's answer is the responder's highest finalization. The member then enters the view after it, whose leader's vote it dropped while it was behind. It waits one more leader timeout, or one more L3 cycle.
- In the runs where the late member missed its first view's leader vote, it first voted 3.6–6.6 s after its own start, however late it was (0.2 s to 10 s; the table below gives the seeds).
- **The 72 s restart lag is a different problem today.** With the real node, a member restarted during a finality stall doesn't advance slowly. It doesn't advance at all (below).

## Late start

### What happens

Scenario `m1_staggered_start`. A member's channels exist only from its start, as on a real network.

1. **The leader's vote is missed.** A member that starts after view 1's leader voted never receives that vote. It receives every other vote.
2. **The batcher can't build a certificate.** With the leader's proposal unknown, it builds a notarization or a finalization only from an already verified quorum. Pending votes are never verified (`simplex/actors/batcher/verifier.rs:541-545`, `601-605`).
3. **Later views don't help.**
   - With the pinned terms (length 1, no optimistic views), only the current view's leader is stamped on its round (`batcher/actor.rs:322-330`; the admission window ends at the term's end, `simplex/mod.rs:780-786`).
   - So votes for v + 1 to v + 3 are buffered but can't be verified before the member enters those views.
   - Votes beyond v + 3 are dropped (`simplex/mod.rs:753-766`), including later views' leader votes.
4. **The way out is L3.**
   - The member nullifies v at its 1 s leader timeout.
   - At the 2 s retry it sends `Stalled` (`voter/actor.rs:606-635`).
   - Its peers answer with their highest finalization F (`resolver/state.rs:325-332`).
5. **It can land stuck again.**
   - It enters F + 1. That view's leader voted before the jump, while F + 1 was beyond v + 3, so the member dropped that vote.
   - Steps 2–4 repeat. It gets out after one more leader timeout when the others are also stuck in F + 1 (its own leader view, nullified on timeout), otherwise after a second L3 cycle.

**Stock CW never reaches step 4.** Each peer broadcasts the certificates it builds (the code L1 removed, `voter/actor.rs:1013-1039` as shipped). The member adopts a certificate from any retained view, ahead of its own included (`Viewport::admits_certificate`). How fast stock CW gets it to its first vote was not measured.

**Bypasses that did not apply here** (Codex round 1). These steps describe the traces above, not every late start:
- **A nullification needs no proposal** (`try_construct_nullification`), in the current view or an admitted future one. A member stuck in a view its peers also nullify leaves on their nullify votes. That is the 4.3 s case below.
- **L2:** a peer on a nullify retry still sends its entry certificate.
- **Marshal's gap repair** needs a known anchor, which the member lacks.

No other mechanism at the pin should have got these traces out sooner.

### Trace

One member 400 ms late, seed 1. Times are ms of simulated time.

- **Views 15–25:** it received every leader's notarize, but was in view 1, so it dropped them.
- **L3:** it got the finalization of view 20 and entered view 21 at 3,537. View 21's leader had voted at 3,420, and the member had dropped that vote at 3,466.
- **Votes for view 22** (leader's at 3,583) were buffered, but the member never left 21 on them.
- **4,537:** it nullified 21.
- **6,537:** its L3 retry brought it to view 32 at 6,687.
- **6,995:** its first notarize, in view 34.

### How late against when it first votes

The probe, not committed, used n = 7, idle, and one member (5) late, with seeds `s × 1000 + late` for s = 1 to 4. Times are ms after that member's start.

| Late by | First finalization | First notarize or finalize |
| --- | --- | --- |
| 100 ms | 131–148 | 32–124 (view 1) |
| 200 ms | 165–3,151 | 168–4,382 |
| 400 ms | 3,119–3,148 | 6,552–6,633 |
| 700 ms | 3,127–3,173 | 4,352–4,528 |
| 1.5 s | 3,069–3,129 | 4,275–6,686 |
| 4 s | 3,089–3,147 | 4,268–6,660 |
| 10 s | 3,113–3,162 | 4,327–6,580 |

- **Runs that missed view 1's leader vote:** every run at 400 ms and later, and seeds 1, 2 and 4 at 200 ms.
  - **The first finalization** is about 3.1 s: the 1 s leader timeout, the 2 s retry, then the fetch.
  - **The first vote** comes about 1.2 s or about 3.4 s after that.
  - At 200 ms, seed 3 joined in view 3 at 168 ms.
- **`m1_staggered_start`'s 400 ms member** (seed `0x5a03`) first votes at 3.6 s.
- **The 6e observation** (a member silent until view 55, about 14.6 s) is probably this cycle repeated. That is an inference: its trace was not rerun. There, members started one after another, and each start's channel registration took about 20 ms of simulated time, so the last members started after view 1's leader voted.
- **With members launched together,** a member 20 ms late joins in view 1, and 0–500 ms apart all join within 0.6 s. Only a member that starts after the leader's vote hits the cycle.

## Restart during a stall (the 72 s draft)

The probe, not committed:
- n = 7, idle;
- finalize votes dropped from 10 s on;
- member 6 killed 10 s into the stall and restarted 10 s later;
- 120 s observed after the restart.

- **What happened:**
  - Member 6 replayed its journal to view 163, sent `Stalled { 163 }` and received one counted L3 reply, the certified notarization of 163.
  - It never moved again: 59 stalled reports, still at view 163 and committed height 79 after 120 s, while member 0 went from view 209 to 659.
  - Leaving 163 needs member 6 to certify that notarization, which never happened. Where certification stops is **unverified**.
  - **The first suspect is BV2** (Codex round 1). Coded marshal's restart path fetches the candidate and its parent, then calls `App::verify`. There, BV2 waits indefinitely on a block more than 10 s old (`crates/node/src/app.rs`), before AP5 runs. View 163's block predates the kill, and the member was down 10 s.
  - The second suspect is AP5's ancestry walk.
  - **Next step:** trace the voter's acceptance, the candidate's age at BV2 and the certification verdict.
  - **Confirmed (2026-12-14, decision 0050):** BV2. In `m1_stall_restart_leaves_its_view` with the old bound, the restarted member's certification called `verify` on its replayed view's block 11.3 s after that block's time, and BV2 kept it pending. BV2's lower bound is dropped.
- **The draft's figure is from before the real node.** Its "one view every 3.4 s" was measured on the stand-in application (2d3). It matches one L3 cycle per view: the 1 s leader timeout, the 2 s retry, then the fetch and an instant certification.
- **So the draft doesn't describe a CW problem,** and should not be filed. The current stall-restart behaviour, stuck until the stall ends, is Kestrel's and still unexplained (above). `m1_stall_recover` passes, because its bar asks the restarted member to catch up only after the lift.

## Options for the late start (owner decision: Patch 3 is a consensus change)

Each is measured against stock CW, where the member joins at once from a peer's certificate.

1. **L3 also asks on the first timeout.**
   - Move `resolver.stalled(view)` above the first-attempt return in `voter::timeout`.
   - Cycle: about 1.1 s instead of 3.1 s. Expected first vote about 2.2 s (two cycles).
   - It changes L3's text and adds no rule. Still at most one stalled ask per node.
   - Cost: every node asks once per leader timeout, for example when a leader is offline.
2. **Option 1, plus an ask straight after any view entered through an L3 reply.**
   - This covers the landing in F + 1. It chases the peers' current view at one round trip per hop, and stops when a hop lands where the leader's vote arrives live.
   - Expected first vote about 1.2 s. One more rule line in L3.
   - **It needs a cap.** One open ask at a time does not bound successive asks: as views advance, follow-ups could chain on valid replies indefinitely. So at most k immediate follow-ups (say 4), then back to timer-driven recovery. The cap gets its own test.
3. **Bring back CW's broadcast for finalizations only** (part of L1 deleted).
   - It removes a Kestrel rule and matches stock CW's recovery.
   - Cost per certificate, per recipient, at minimum quorum, signature bytes only: 12,420 B at n = 7 (5 signatures) and 211,140 B at n = 127 (85). Sent to every peer, that is about 75 KB and 26.6 MB per sender per certificate. That is the bandwidth L1 exists to save (T10).

**The 2.2 s and 1.2 s are estimates,** not measurements.

**Recommendation: option 2, with its cap.** It's the smallest change that gets a late member voting in about a second, and it keeps L1's bandwidth. Option 1 alone halves the delay. The test written first: `m1_staggered_start`'s 400 ms member votes within 2 s of its start (currently 3.6 s).

**A spec correction, whichever option is chosen.** L3's rationale says a node a little behind "buffers votes up to v + 3 and can assemble those views' certificates itself". At the pin, those votes are buffered but can't be verified until the node enters the view. In the view it is in, it can't verify any vote while it lacks the leader's.
