# Codex review: consensus spec — findings

## Round 1 (2026-12-09)

Verdict and findings as relayed by the owner, saved verbatim:

```text
Codex consensus spec review: approve with fixes (save verbatim as prompts/reviews/consensus-spec-codex-findings.md, Round 1). Apply:
HIGH
- L3: enforce a global bound — at most one outstanding L3 request per node; a new one replaces the old; retire it on settlement or finalization as specified. Test the bound across a long period without finalization.
- M2–M3: scope the Quint model explicitly (single-view terms, notarization stands in for certification, same-term and parent-readiness gates omitted); list each omitted pinned transition with its code reference and which implementation test covers it instead. Don't enlarge the model.
MEDIUM/LOW
- Separate committee admission (W1) from certificate-verifier construction; one shared weighted verifier; the wallet verifies under E3 without admission checks. Tests for both.
- L3 recovery: state eventual recovery under explicit resolver and certification assumptions; drop the one-retry-plus-one-RTT claim; measure latency in T11.
- Reword the stalled-voter claim to the "sufficiently behind" case.
- Nightly negative control must assert an actual Safety violation, not any nonzero exit.
- T3–T6: deterministic scenarios where only L3 can restore progress, asserting the recovery path used; cover recovery via nullification and via finalization separately.
- W5: distinguish quorum equivalence from reconstruction sufficiency; B2 possible vs guaranteed reconstruction.
- O-C6: pin the modeled leader configuration (rotation, one-view nullification).
- Add Codex's tests (cap arithmetic near u64::MAX with widened math, B3 durability at the instant of each finalize release, T11 pass/fail thresholds from the design's pass bars, non-vacuous T12).
- Label each claim as proof, randomized model check, or implementation test.
Push to PR #15. No further Codex round; tell me when done.
```

### Disposition

| Finding | Where it is addressed |
| --- | --- |
| L3 global bound | L3: `Stalled` message and ask, at most one per node, replaced by a later stall, retired by settlement or finalization; unit test `stalled_asks_bounded_without_finalization`; T17 |
| Quint scope | M2a: configuration assumed, simplifications, table of omitted pinned transitions with CW references and covering tests; the model is unchanged |
| Admission vs verifier | W1 (`AdmittedCommittee`), V1 (`CommitteeVerifier` shared with wallets, `Scheme` built only from an admitted committee); tests `scheme_requires_admitted_committee`, `wallet_verifier_accepts_e3_committee_breaking_w1`, `scheme_and_verifier_agree` |
| L3 recovery | L3 "Recovery" under A1–A3; timing claim removed from L3, the security argument and decision 0022; T11 reports recovery latency |
| "Sufficiently behind" | L3, point 2: votes up to v + 3 are buffered under the pinned configuration; the claim applies beyond that |
| Nightly negative control | `.github/workflows/nightly.yml` checks for `[violation]` and `Invariant violated`; checked locally both ways |
| T3–T6 deterministic L3 checks | Test plan "L3 recovery checks": certificate channel cut, recovery-path counter, L3-disabled control, recovery by finalization and by nullification |
| W5 and B2 | W5 separates quorum equivalence from reconstruction sufficiency; B2 separates possible from guaranteed |
| O-C6 | Pinned: `RoundRobin` with `Terms::rotating()`, `Handoff::Wait`; `engine_config_is_pinned` |
| Added tests | `committee_cap_near_u64_max`, `finalize_release_requires_synced_block`, T11 pass bars (p50 ≤ 0.35 s, p99 ≤ 1 s) and T10 (≤ 25 Mbps), non-vacuous T12 |
| Labels | Every rule's Evidence line is labelled proof, model check or test; security-argument paragraphs too |
