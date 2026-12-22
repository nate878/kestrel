# 0056: a certification cancelled by a timely finalization is no deadline miss

Date: 2026-12-21
Status: accepted (owner, 2026-12-21)

## Context
- **The rule so far.** Decision 0042's proof counts every certification that misses its view's deadline, and says "A certification cancelled before it finishes counts as a miss." Decision 0048 observes a miss as a reported notarization with no finalize vote.
- **What happened.** `m1_stall_recover` (seed 0x2d3) failed the nightly run with the same two misses in all four logs still readable (2026-12-16, 12-17, 12-19 and 12-20), and the same again locally. Both came about 12 s after the stall lifted:

    | Member | View | Entered | Notarized | Finalized | Its execution would have ended |
    | --- | --- | ---: | ---: | ---: | ---: |
    | 5 | 429 | 191,316 | 192,118 | 192,311 | 192,309 |
    | 1 | 430 | 192,269 | 192,579 | 192,747 | 192,758 |

    Times are ms of simulated time. Execution is not the last step of a certification, so member 5's was still running too.
- **Why.** Five of seven members finalize a view. CW's voter then cancels a certification still running (`simplex/actors/voter/state.rs:689-695`) and withholds the finalize vote, since neither is needed (`state.rs:774-778`). Both members were about 1 s or less into the view, sent no nullify vote, and were only the last to certify, while their stores committed the stall's backlog.
- No member can promise to certify before the others finalize, so the old rule failed runs in which nothing was late.

## Decision
- **Replaces one sentence of decision 0042** ("The sim's proof"): "A certification cancelled before it finishes counts as a miss." The rest of 0042 stands, its pass bar included.
- **The new rule.** A certification that sent no finalize vote counts as a miss, unless the member:
  - reported the finalization of that same view within the certification timeout (1.5 s) of entering the view, and
  - sent no nullify vote in that view, and
  - no member's voter logged a refusal of that view.
- **What still counts:** a timeout (the voter nullifies), a refusal, a finalization after the deadline or before the entry recorded, no finalization, and a view the member never reported entering.
- **Refusals need their own evidence.** After a refusal the voter nullifies at once only while it has skip budget; otherwise it waits for the deadline (`simplex/actors/voter/state.rs:951-968`), and a finalization can come first. After a stall the members are past that budget. The voter reports only successful certifications, but logs each refusal, so the run captures that log (`sim/src/capture.rs`, `Refusals`). The log names the view, not the member, so one refusal keeps the whole view from being excused.
- **Strict where in doubt:** CW also cancels a certification when a later view finalizes. Without the view's own finalization in time, that still counts.
- **View entry as observed:** the member's first report that the view before was certified, nullified or finalized, the three events on which CW enters the next view (Kestrel's terms are one view long).
- **It applies to every member.** For the restarted one it changes the result only outside its window, but its reported count of misses no longer includes the excused ones.
- **The run reports what it excused:** the number, with each member, view and time for the members that stayed up.
- This amends decision 0048's "deadline miss, as observed" in the same way.

## Alternatives considered
- **A hook in the vendored voter** for each certification's outcome: exact, but a consensus patch for a test.
- **Reading a refusal from the nullify vote alone** (this decision's first draft): it excuses a refusal made without skip budget.
- **Keeping the rule:** it requires every member to beat the committee's finalization, which nothing guarantees.
- **Another seed:** it hides the case and leaves the rule wrong.

## Consequences
- **Rules:** one sentence of 0042 is replaced; no node behaviour, spec rule or bar in milliseconds changes.
- **Proved by** `only_a_timely_finalization_excuses_a_certification` (with the two cases above) and `refusals_are_captured` (a real refusal, in the pinned voter), both in the pull request suite, and `m1_stall_recover` at seed 0x2d3 (nightly).
- **Not seen by this check:** a view that is never notarized. After the lift the members nullify views until their stores are within 64 blocks of the finalized one (execution AP5); STATUS carries that as a question.
- Revisit if a run excuses many certifications: it would mean the store is often the slowest part of a view.
