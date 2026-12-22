# 0058: the payment bar is 500 ms at 7 validators and 600 ms at 13

Date: 2026-12-22
Status: accepted (owner, 2026-12-22)

## Context
- **The bar so far.** Design S1 asks for a wallet-observed payment p50 of at most 0.5 s. `t10_t11_measure` has enforced 500 ms in the healthy loaded runs at both sizes since 2026-12-11, when the load handed each transfer straight to the members. n = 13 gave 477 ms then.
- **What changed.** Since #101 (decision 0052, D-3) the load's client reaches the members over a simulated link, and the figure starts when the client sends. #101 reported n = 7 (389 → 435 ms) but not n = 13. The nightly job then stopped at `m1_stall_recover` before it reached n = 13, so the miss went unseen until that check was fixed (decision 0056).
- **The cause, checked** at n = 13 with one seed and a 20 s window:

    | Build | Payment p50 | Finality p50 |
    | --- | ---: | ---: |
    | #100 merged, before the client's link | 492 ms | 342 ms |
    | #101 merged, with it | 536 ms | 341 ms |
    | This branch | 543 ms | 343 ms |
    | This branch, the client's link at zero latency | 496 ms | 343 ms |

    Consensus did not slow down. The figure now counts about 45 ms that a wallet does wait for.

## Decision
- **The payment p50 bar is at most 500 ms at n = 7 and at most 600 ms at n = 13,** in the healthy loaded runs of plain transfers. Everywhere else payment latency stays reported, not enforced.
- **The figure keeps including the client's link.** Design S1 states both numbers.
- Block finality (p50 350 ms, p99 1 s) and upload (25 Mbps) keep their bars at both sizes.

## Alternatives considered
- Report the figure at n = 13 without enforcing one: a real regression there would pass unseen.
- Keep 500 ms at n = 13 and look for time to save: the nightly run would stay red until that work landed.
- Start the clock at the members again: it would hide a delay every wallet has.

## Consequences
- Both sizes keep a margin of about 60 ms: 436–437 ms against 500, and 535–543 ms against 600.
- The figure still leaves out the way back to the wallet (one way 20–60 ms on the home profile) and all CPU time. So it is a lower bound, and at n = 13 a real wallet's p50 may be close to 600 ms. ROADMAP's PR 10 measures real processes; revisit the bar with its figures.
- The scenario applies 600 ms to any size above 7. Only 7 and 13 are run.
