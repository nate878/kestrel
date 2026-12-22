# M1 nightly `m1_stall_recover`: review findings and dispositions

Decision 0056's check. Round budget: 1 (tests). Codex round 1 (output `m1-stall-recover-nightly-codex-r1-output.md`): **approve with fixes**, no High. Every finding is fixed; the budget is spent.

| # | Severity | Finding | Disposition |
| --- | --- | --- | --- |
| 1 | Medium | Times cut to whole milliseconds could excuse a finalization just past the deadline. | **Fixed.** The probe keeps view entries and finalizations as `SystemTime`; the test covers the deadline and one nanosecond past it. |
| 2 | Low | No test fails if the refusal lookup is removed. | **Fixed.** The lookup is inside the tested rule, with a refusal no nullify vote shows; `refusals_are_captured` now needs more than one refused view. |
| 3 | Low | Status lines of decisions 0042 and 0048 were annotated, though records are never rewritten. | **Fixed.** Both are unchanged; 0056 names the sentence it replaces. |

Codex also suggested sharing code between the two log subscribers in `sim/src/capture.rs`. Not done: about ten lines of empty methods, and each capture rule reads on its own.

**Reviewer agent, before Codex:** no High, one Medium and six Lows, each fixed or recorded in decision 0056. The Medium: a voter past its skip budget sends no nullify vote straight after a refusal, so a refusal could have been excused. The run now captures the voter's log of each refusal.
