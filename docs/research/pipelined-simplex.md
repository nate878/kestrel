# Research note: pipelined Simplex (stable terms, optimistic validation, pipelined handoff)

Date: 2026-12-10. Status: note only. Nothing here changes a spec, the model or the code. Consensus spec O-C6 stays pinned: `Terms::rotating()`, zero optimistic views, every handoff answered `Handoff::Wait`.

Sources: Commonware at the pin `2a4fd93`. `consensus/src/simplex/mod.rs:191-337` explains same-term vote safety, optimistic validation and pipelined handoff; `consensus/src/simplex/elector.rs:77-135` defines `Terms`. Measured numbers are from S1 PR 5c (`docs/STATUS.md`).

## What Commonware offers

Three features, each off under O-C6:

| Feature | What it does | Needs |
| --- | --- | --- |
| **Stable leader terms** (`Terms::stable`, length > 1) | One leader serves several consecutive views. A nullification covers the rest of the term. | A finalize gate: a validator that voted `nullify(u)` withholds `finalize` for later views of that term until it sees a same-term finalization at or above u. A stall timeout bounds a stuck term. |
| **Optimistic validation** (`optimistic_views` > 0) | Within a term, a validator verifies and votes `notarize` on a proposal before its parent is certified, up to `optimistic_views` past the last directly notarized view. | Stable terms; wider vote-admission windows (up to 2·`optimistic_views` + 1 ahead, plus a next-term lane). |
| **Pipelined handoff** (`Handoff::Stage` or `Handoff::Vote`) | The incoming leader prepares its first proposal, and with `Vote` casts its own notarize, before the parent certifies. | A `Scheduled` elector (`RoundRobin` is one); the application's `prepare`. With `Vote`, the incoming leader trusts the outgoing leader not to equivocate and to finish its term. |

## Benefit

Commonware's own estimate: with `Handoff::Vote` and rotating leaders, network-bound view time drops from two trips to one, because a proposal travels in parallel with its parent's votes. With stable terms, optimistic validation already pipelines every view but the term start.

For Kestrel, measured at 300 payments/s on the simulated home profile (one-way latency 20–60 ms), healthy p50 finality was 286 ms (n = 7) and 334 ms (n = 13), and payment p50 was 415 and 476 ms. A view is about 250 ms at load, set by the block cadence. Saving one one-way trip per view (about 20–60 ms) mostly shortens the time from a payment's arrival to its block's proposal, so it lowers payment latency and allows more views per second. It barely changes one block's propose-to-finalize latency.
- Estimated gain: tens of milliseconds of payment p50, not a step change.
- These are network-only numbers, because the simulation charged no CPU time. M1's end-to-end characterization may show CPU, disk sync or execution dominating instead, which pipelining does not help.

## Extra correctness requirements

Each requirement below would have to be specified, modelled and tested before any of this is turned on:

1. **Same-term vote safety.** With terms longer than one view, a nullification covers several views. Safety relies on the finalize gate's invariant: no nullification at u ≤ v in a term where v is finalized. The Quint model (consensus spec M2a) assumes term length 1 and must be extended to cover the gate, its healing and the stall timeout.
2. **Durable signing.** Every vote stays in the vote journal before it leaves the process (hard rule). The gate's input, a validator's own `nullify` votes, must be rebuilt exactly from the journal after a crash, or a restarted validator could reopen the gate early. Patch 4 (stop on conflicting own votes at replay) must cover the optimistic votes too. More votes per second means more journal syncs: S5's flush-latency numbers would bound `optimistic_views`.
3. **Patch 2 (post-quantum votes).** No change to the scheme: early and optimistic votes are ordinary votes, deterministic as Commonware requires of every vote. Each optimistic vote is still a 2.6 KB composite signature. The wider admission windows multiply buffered votes per peer: (2·`optimistic_views` + 1) views × 3 kinds × n × 2.6 KB. That stays bounded, but must be re-checked against the network-input rule.
4. **Patch 3 (local certificates).** Validators assemble certificates from votes they hold. Optimistic votes count only once their ancestry certifies, and inert votes above a failed view must never be assembled into a certificate that crosses the gate. The stalled-view fetch (L3) assumes the v + 3 buffering of rotating terms and must be re-derived for the new windows.
5. **Weights.** Patch 1's equivalences (W3) are about seats and quorums and are unaffected. The finalize gate's quorum-intersection argument must be re-stated with weights.
6. **Home leaders.** The design relies on "leaders rotate every view, so a flooded home connection costs one timeout". A stable term led by a flooded home validator stalls for up to the stall timeout instead. T9 (flooded leader) would need a term-length variant. With `Handoff::Vote`, a crashing outgoing leader also costs the incoming term.

## What would justify a future milestone

All of these, measured, not modelled:
- **M1's end-to-end characterization** (real crypto, execution, storage, transport) shows that network trips, not CPU or disk sync, dominate view time at n = 13.
- **A simulation A/B** (same seeds, rotating with `Handoff::Vote` against the pinned O-C6) shows at least a 20% lower payment p50, or at least 25% more sustained payments/s at the same upload, on the home profile at n = 13. It must also show no worse p99 under T8's loss and T9's flooded leader.
- **The Quint model**, extended for the chosen feature, passes, and T6's crash points include the new journal paths.

The cheapest first candidate is **rotating terms with `Handoff::Vote`**. It keeps term length 1, so no finalize gate and no nullification covering several views, and it keeps the flooded-leader bound. Stable terms and optimistic validation come after it, and only if the A/B shows the term-start trip is what is left.
