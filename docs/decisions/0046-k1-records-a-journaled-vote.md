# 0046: K1 records a journaled vote at start (signer K1 step 6; AR4)

Date: 2026-12-14
Status: accepted (owner, 2026-12-14, after 6c's Codex round 1)

## Context
K3 relied on two sources of own votes: the vote channel's sender while the node runs, and the voter's replay reports at start (decision 0041, D-1). AR4 assumed that a crash between a durable vote and K3's write was healed by the replay report at the next start. At the pin, CW's voter skips every replayed artifact at or below its replay floor before reporting it (`simplex/actors/voter/actor.rs:1166-1168`). Votes below the floor are never reported.

The resulting sequence:
1. The node votes, and its journal is durable.
2. It crashes before K3's write.
3. It restarts with a floor above that vote, then stops before voting again.
4. Its journal is lost.

K1 then sees `voted = 0` and starts the key. Its floor now comes from marshal's archive, which can be below the lost journal's, so the key could sign again in views it voted in (Codex round 1 on #89).

## Decision
- **K1 step 6:** before returning the key, if partition `voter-<c>-<e>` holds a blob and BINDING has `voted = 0` or `last_voted_epoch < e`, write BINDING = (`c`, 1, `e`) with both syncs (Writes; decision 0040, D-4).
- **It is conservative.** A journal may hold only certificates and no own vote. Recording a vote then can only retire the key later, if the journal is lost; it never starts a key that should not vote.
- **AR4 ends at the next start.** A loss before that start is still inside AR4's window.
- **Tests:** `journal_with_older_binding_records_the_vote_at_start`, and `crash_stop_and_lost_journal_never_restart_the_key`, which runs the sequence above and starts the key without the rule.

## Alternatives considered
- **A CW patch so the voter reports own votes below its floor:** a new consensus patch for what one local check covers.
- **Accepting and documenting the gap:** it widens AR4 from one sync to an unbounded time between stops.

## Consequences
- Rules: one added (K1 step 6). AR4's text is narrowed, and O1 notes the closed path.
- Cost: one blob listing at each start, and at most one record write per epoch, which K3 would make anyway.
