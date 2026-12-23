# The nightly long simulations across six runners: review findings and dispositions

Round budget: 1 (tests and CI); spent. The reviewer agent ran first: no High or Medium, five Low. Three are fixed: two comments, and the filters (Codex finding 1). The fourth, that no run has shown the parts fit, is Codex finding 3. The fifth is left: `CLAUDE.md` and `docs/design/kestrel-testnet-plan.md` say long simulations run in CI, without naming the one local-only exception that STATUS and `sim/README.md` record.

Codex round 1 (output `m1-nightly-fits-ci-codex-r1-output.md`): **approve with fixes**, two Medium, one Low.

| # | Severity | Finding | Disposition |
| --- | --- | --- | --- |
| 1 | Medium | A future test's name could match two parts. | **Fixed:** the 13-validator filters start at `::t10_t11_n13_long_` and `::t10_t11_extra_n13_long_`, so no name matches two. |
| 2 | Medium | A run added to `CORE`, `SPLIT` or `EXTRA` could be left without its long 13-validator test. | **Fixed:** the ten tests come from one list, and `every_run_has_its_n13_long_test` compares it with the three sets. |
| 3 | Low | That every part fits its runner is unverified. | **Reworded.** Each 13-validator run's peak and time are measured locally, in the pull request. Only a nightly run on CI can confirm the rest. |

Not added: a CI check that the six filters are disjoint and complete. It was checked by listing them with the workflow's own command: every eligible test, each once. The last two parts take whatever the others do not.
