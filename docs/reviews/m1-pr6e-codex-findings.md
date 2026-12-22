# M1 PR 6e: Codex findings and dispositions

Round budget: 1 (tests and test tooling). Round 1 (`m1-pr6e-codex-r1.md`, output `m1-pr6e-codex-r1-output.md`): **approve with fixes**, no High, five Mediums. Every Medium is about how faithfully a check observes its condition; none changes the node's behaviour. The round's budget is spent, so no second round: each finding is fixed below or recorded as a limit for the owner.

| # | Finding | Disposition |
| --- | --- | --- |
| 1 | `m1_stall_recover`: a finalize vote is a proxy for "certified by the deadline". It can miss a timely certification that sends no finalize, and a late one after a view jump. The run also may end before the restarted member's window closes. | **Partly fixed.** The run now observes past the restarted member's window (its first certification + 10 s + 4 s) before judging. **Limit, for the owner:** the exact measure needs each member's view entry and certification outcome. CW's voter journals its certification (`Artifact::Certification`) but reports neither to the reporter. Getting them means either a Kestrel hook inside the vendored voter (a consensus patch) or a probe reading the voter's journal. Decision 0048 records the proxy as observed. |
| 2 | F6 checks only delivered blocks, and judges the proposer's committed height at its notarize vote, not at its build. | **Limit, recorded.** The K check covers every finalized block, which includes every block of the stall chain once the lift finalizes it. A proposal that is never finalized is not seen: no tap shows the leader's build. A commit between a build and its notarize vote is impossible in the stall, where nothing finalizes. |
| 3 | `s4_catch_up`: reading the held member's tip through `agreed_tips` can wait on its store lock, which the held commit keeps. The redelivery check accepted any height. | **Fixed.** The held tip is read from its published tip, without the lock. The probe now records the redelivered heights, and the check requires the held height. |
| 4 | T10's healthy "first sends" run skipped the votes-burst check. | **Fixed.** Every `Fault::None` run asserts that no own vote is refused. |
| 5 | During the stall, finalize votes were dropped before the ledger's watcher saw them, so B3 was not judged at their release. | **Fixed.** The watcher is now outermost on the vote channel: every own vote is judged (B3, D4) before the stall's filter may drop it. This order was inherited from PR 5c. |

Also noted by Codex, no change:
- The release API gains `engine::Config::tap: Option<()>` (decision 0048).
- A stale resend can change a transfer's ID while the original is still queued. Both carry the same nonce, so at most one commits.
- Fixed-seed trace equality is unverified. Signing draws from the run's seed (`sign_hedged_for_test`).
