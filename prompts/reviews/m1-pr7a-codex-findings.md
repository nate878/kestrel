# M1 PR 7a: Codex findings

Review budget: up to 3 rounds (network input bounds, a hard rule). Prompts and outputs: `m1-pr7a-codex-r1.md`, `m1-pr7a-codex-r1-output.md`, `m1-pr7a-codex-r2.md`, `m1-pr7a-codex-r2-output.md`, `m1-pr7a-codex-r3.md`, `m1-pr7a-codex-r3-output.md` (`codex exec -s read-only`, run locally; tests not run).

## Round 1: approve with fixes, no High

| # | Severity | Finding | Outcome |
| --- | --- | --- | --- |
| 1 | Medium | D-4's pacing ran inline, so one client's reply quota held back every other client's replies. | **Fixed.** A reply over its client's quota goes into a set of held replies (`clients::pace`), due when `check` says, and the task keeps serving others. Held replies count within `WAITING` (67). Test `one_clients_backlog_does_not_delay_another`: another client's answer leaves within 100 ms while one client's 20 drain over more than 1 s. Control: with inline pacing, it fails. |
| 2 | Medium | Proof serving disabled while a reply waited for its quota could still send a proof (P5). | **Fixed.** `Ingress::last_check` re-reads the flag just before any reply leaves, turning it into `busy` with its own `id`. Test `disabled_while_held_answers_busy`: of ten answers released together, the first leaves as a proof, the fifth disables serving, and the other eight leave `busy`. Control: without the check, it fails. |
| 3 | Low | Storage P2 said the transport drops frames over 128 bytes and implied per-peer queue slots. | **Fixed.** P2 step 1: frames wait in CW's shared mailbox for the channel; the 128-byte check runs when Kestrel takes a frame from it. C2's byte total holds (Codex agrees); its per-peer wording predates this PR. |
| 4 | Low | `oversized_reply_disables_proof_service` passed with B1's encoding guard broken: its oversized finalization failed `finalized_block` first. | **Fixed.** The bundle is now consistent (a terminal anchor, a finalization naming it) with a committee record over `COMMITTEE_RECORD_MAX`, so only B1's bound refuses it. |

Missing tests Codex listed:
- Another client's reply latency under a backlog: added (finding 1).
- Disabled during a quota wait: added (finding 2).
- Real post-genesis marshal evidence for state and receipt replies: 7b's `m1_proof_round_trip` (the engine test has a fresh member, which marshal never gives a finalization).
- Each client task's failure isolated: the transaction task is the one `client_tasks_stop_on_store_failure` reaches first; the verifier and builders take the same empty-slot path (`published_store!`; `serve`'s builder refuses an empty slot with `Halt`). Not split further.
- The budget exhausted through the channel, and unequal-size same-nonce candidates: T3's budget is `verification_budget`'s (admission), unchanged here; `same_nonce_highest_tip_first` ranks by `Priority`, the tip-per-byte comparison `order_by_tip_per_byte` already covers at unequal sizes.

Round 1 changed behaviour (findings 1 and 2), so round 2 runs.

## Round 2: reject (one High)

| # | Severity | Finding | Outcome |
| --- | --- | --- | --- |
| 1 | High | A held reply (D-4) could retry without bound: a fresh reply for the same client could take the quota's token before the held one woke, and each denial scheduled another attempt. | **Fixed by deleting D-4.** D-4 was 7a's own mechanism, not yet approved, and drew a Medium (round 1) then a High (round 2). Rather than add per-client queues and retry caps, replies go through CW's `send` again, which drops a recipient over its rate, as CW's resolver accepts. Removed with it: `pace`, `try_send`, the held set, `Ingress::last_check` (a reply now leaves right after `reply_frame`'s own last check), and the tests `one_clients_backlog_does_not_delay_another` and `disabled_while_held_answers_busy`. `answers_in_flight_bounded` now asserts one answer per client after release (CW drops the rest). Decision 0052 D-4 records the trade-off for the owner. |
| 2 | Medium | Assembling a reply inline (marshal's `GetFinalization`, an archive read) stalled the whole proof channel. | **Fixed.** Each queued request's answer is awaited and its frame assembled inside the bounded set of awaited answers (`WAITING`), so the loop only reads frames and sends. Test `slow_lookup_holds_back_no_other_client`: with marshal's first lookup never returning, another client's proof still arrives. Control: with the set capped at 1, it hangs. No timeout on the lookup: a stuck lookup holds one of the 67 entries, and marshal not answering is a node that has stopped anyway. |
| 3 | Low | A proof built before the store slot emptied can be sent after. | **Answered.** The proof was built from one consistent read at the published tip and self-checked (P1, P5); the engine stops the node on the store's error. Nothing wrong is sent. |
| 4 | Low | Network C2 implied per-peer queue slots. | **Fixed.** C2: one mailbox per channel, shared by all peers, of burst × `max_peers` frames (CW `authenticated/channels.rs:216-226`). The byte total is unchanged. |

Missing tests Codex listed: `answers_in_flight_bounded` still passing with the `WAITING` gate removed is expected, since ingress answers `busy` beyond its queue first; the gate guards answers awaiting assembly (`slow_lookup_holds_back_no_other_client`). The rest are as answered in round 1: real post-genesis evidence is 7b's `m1_proof_round_trip`.

Round 3, the last of the budget, reviews the deletion.

## Round 3 (last of the budget): approve with fixes, no High

The round 2 High is resolved: one non-blocking `send` per reply, no held-reply path left.

| # | Severity | Finding | Outcome |
| --- | --- | --- | --- |
| 1 | Medium | Slow-lookup isolation is narrower than documented: marshal answers `GetFinalization` one at a time in its actor, and at 67 pending answers even requests needing no lookup wait or drop. | **Documented** (module docs, README, decision 0052). The suggested behaviour change (keep reading at saturation and answer `busy`) is not made: the review budget is spent, so it goes to the owner. |
| 2 | Low | Decision 0052 D-4 overstated delivery: CW throttles requests inbound but drops replies outbound, so bunched replies can be lost even for a client that waits for each reply. | **Fixed** (D-4's text). |
| 3 | Low | P5's test citation said "or none" where the test supplies malformed bytes. | **Fixed** ("or one that does not decode"); absence is `busy_without_finalization`'s. |

Missing tests Codex listed (not added; the budget is spent): the 67 cap held through saturation of slow assemblies; post-genesis marshal bundles (7b's `m1_proof_round_trip`); each client task's failure isolated; unequal-size same-nonce candidates and the verifier budget through the channel.

The budget (3 rounds) is used. No further round.

