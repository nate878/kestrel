# M1 PR 10a: Codex findings and responses

Round 1 of 1. Output: `m1-pr10a-codex-r1-output.md`. Verdict: approve with fixes, no High.

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | Low | A closed receiver busy-loops to the deadline, then reports a missing frame. | Yes (CW returns `NetworkClosed`). | **Fixed:** `recv_within` returns the error and the test fails at once. |
| 2 | Low | A receive can cross the deadline and still count. | Yes. | **Fixed:** each wait is capped at the time left. |
| 3 | Simplify | Keep a flag, not every frame; fail at once on another sender. | Yes. | **Applied.** |
| 4 | Info | B1's LAN part is not built here. | Yes. | M2 PR 1a. |
