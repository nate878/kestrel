# 0062: a bar for first-time senders

Date: 2026-12-23
Status: accepted (owner, 2026-12-23, on #135)

## Context
Decision 0060 (D-2) left first-time senders without a bar until the simulated first-send load was fixed. It is fixed in #135, and half the committed transfers are now first sends for the whole run. Measured on healthy links at 300 transfers a second, with no CPU or disk time charged:

| | Finality p50 / p99 | Payment p50 | Upload, largest |
| --- | ---: | ---: | ---: |
| n = 7, 20 s | 350 / 388 ms | 554 ms | 17.1 Mbps |
| n = 7, 300 s | 353 / 397 ms | 564 ms | 17.1 Mbps |
| n = 13, 200 s | 552 / 596 ms | 861 ms | 20.5 Mbps |
| n = 13, 150 s, its nightly length | 551 / 593 ms | 860 ms | 20.5 Mbps |

## Decision
- **The healthy runs with half the transfers first sends must meet:**

| | n = 7 | n = 13 |
| --- | ---: | ---: |
| Finality p50 | 400 ms | 600 ms |
| Payment p50 | 600 ms | 950 ms |
| Finality p99 | 1 s | 1 s |
| Upload | 25 Mbps | 25 Mbps |

- **Condition (owner):** a longer run at n = 7 had to confirm the 20 s figures before the bar is enforced. The 300 s run does, so `t10_t11_measure.rs` enforces it.
- Plain transfers keep decision 0058's bar.

## Alternatives considered
- Report these figures without a bar: a regression for new users would pass unseen.
- One bar for both sizes: at n = 7 it would be too loose to notice one.

## Consequences
- The bar catches regressions in the simulation. It promises no wallet that time: real validators also spend CPU and disk time.
- Half first sends is far above what a small community would send.
