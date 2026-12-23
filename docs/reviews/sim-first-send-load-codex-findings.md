# Codex review: the simulated first-send load (#135)

Round 1 (2026-12-23), the only one (test tooling): approve with fixes. Full answer: `sim-first-send-load-codex-r1-output.md`.

| # | Severity | Finding | Outcome |
| --- | --- | --- | --- |
| 1 | Medium | After a switch to a member that is behind, the load could send an account's keys again | Fixed: whether the keys are stored follows from the highest committed nonce seen (`Sending::has_keys`), with a test |
| 2 | Low | `next()` drops a store error and skips the slot | Not changed: it was there before this PR |

Tests it asked for and not added: the whole generator over a member's rollback (the state it uses is tested alone), the 45% bound at its edge, and the meter with duplicate reports (unchanged code).
