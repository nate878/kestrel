# M1 PR 10b: Codex findings and responses

Round 1 of 1. Output: `m1-pr10b-codex-r1-output.md`. Verdict: approve with fixes, no High.

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | Medium | The latency test can start before the node listeners bind; a refused dial spends the 1 s reservation cooldown. | Yes (CW `listener.rs`, `tracker/record.rs` `reserve`). | **Fixed:** the timer starts once a TCP connection to every listener succeeds. The test still fails with the old 500 ms (the fourth dial cannot start before 1.5 s). |
| 2 | Low | The README stated sub-second linking as a guarantee. | Yes. | **Fixed:** stated as a loopback measurement. No spec rule added: the dial cadence is CW configuration, not a Kestrel rule. |
| 3 | Simplify | Make `CLIENT_DIAL_FREQUENCY` private. | Yes. | **Applied.** |
| 4 | Info | B1's LAN part is not built here. | Yes. | M2 PR 1a. |
