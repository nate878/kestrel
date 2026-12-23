# M1 nightly `m1_stall_recover`: review findings and dispositions

Decision 0056's check. Round budget: 1 (tests). Codex round 1 (output `m1-stall-recover-nightly-codex-r1-output.md`): **approve with fixes**, no High. Every finding is fixed; the budget is spent.

| # | Severity | Finding | Disposition |
| --- | --- | --- | --- |
| 1 | Medium | Times cut to whole milliseconds could excuse a finalization just past the deadline. | **Fixed.** The probe keeps view entries and finalizations as `SystemTime`; the test covers the deadline and one nanosecond past it. |
| 2 | Low | No test fails if the refusal lookup is removed. | **Fixed.** The lookup is inside the tested rule, with a refusal no nullify vote shows; `refusals_are_captured` now needs more than one refused view. |
| 3 | Low | Status lines of decisions 0042 and 0048 were annotated, though records are never rewritten. | **Fixed.** Both are unchanged; 0056 names the sentence it replaces. |

Codex also suggested sharing code between the two log subscribers in `sim/src/capture.rs`. Not done: about ten lines of empty methods, and each capture rule reads on its own.

**Reviewer agent, before Codex:** no High, one Medium and six Lows, each fixed or recorded in decision 0056. The Medium: a voter past its skip budget sends no nullify vote straight after a refusal, so a refusal could have been excused. The run now captures the voter's log of each refusal.

## The payment bar at 13 validators (decision 0058)

Reviewed at the owner's request, as its own change. Reviewer agent first: no High, two Medium and five Low, all fixed or recorded as a STATUS follow-up. Then Codex (output `m1-stall-recover-nightly-codex-r2-output.md`): **approve with fixes**, no High. Both findings predate the change.

| # | Severity | Finding | Disposition |
| --- | --- | --- | --- |
| 1 | Medium | A loaded run with no payment samples passes the payment bar: an empty percentile is 0. | **Fixed.** The healthy loaded run now needs a sample for every finalized payment at every live member, and more than none. |
| 2 | Low | A payment without a submission time is left out of the percentile unseen. | **Fixed** by the same check. |

Not added: unit tests of the bar's edges (500 and 501 ms, 600 and 601 ms). The rule is one comparison with a constant.
