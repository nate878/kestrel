**Verdict: approve with fixes.** No High found. Several assertions can pass without exercising their stated conditions.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [m1_stall_recover.rs:83](/home/nate/kestrel-wt/pr6e/sim/src/scenarios/m1_stall_recover.rs:83) | Finalize votes misclassify certification deadlines in both directions. | CW `voter/state.rs:473,640,774` times only the current view, preserves certification across nullification, and can withhold finalize after timely success. After a view jump, late certification can still produce a vote. The run also never guarantees observation past the restart grace period. | Record view entry, certification outcome and cancellation. Compare completion with entry + 1.5 s and observe a settled interval beyond grace. |
| Medium | [m1_stall_recover.rs:92](/home/nate/kestrel-wt/pr6e/sim/src/scenarios/m1_stall_recover.rs:92) | F6 misses proposals that never reach delivery and can undercount depth. | `probe.rs:181` fills height and transfers at delivery. `votes.rs:249` timestamps the vote, allowing a commit between build and vote to lower the measured depth. | Capture height, transfer count and committed height at build. |
| Medium | [s4_catch_up.rs:56](/home/nate/kestrel-wt/pr6e/sim/src/scenarios/s4_catch_up.rs:56) | The crash check can hang and redelivery can pass on the wrong block. | The charge holds the writer lock before AP3 acknowledges. `agreed_tips` can choose the held store and wait on that lock. The counter accepts any already-committed height. | Read the published tip before kill and require post-restart redelivery of the held digest. |
| Medium | [t10_t11_measure.rs:231](/home/nate/kestrel-wt/pr6e/sim/src/scenarios/t10_t11_measure.rs:231) | The healthy first-sends run skips the burst assertion. | `!load.fresh` gates the assertion. The recipient comparison matches CW’s limiter in the ungated healthy path. | Assert zero refusals for every `Fault::None` run. |
| Medium | [votes.rs:262](/home/nate/kestrel-wt/pr6e/sim/src/coded/votes.rs:262) | Stall finalizes bypass B3’s synchronous release check. | The filter returns before `Watched::send`. CW publishes to the batcher first, whose later report cannot establish durability at release. | Put the B3 watcher outside the filter. |

The release API gains `Config::tap: Option<()>`. The callbacks, wrappers and charge work are cfg-gated. Source inspection confirms M3/D4/V4/V5 wiring, the B3 cache layout, namespace propagation, verifier supervision and store-before-admission lock order. The shared generator can retain a target snapshot through kill, which clears the store slot. The load uses one nonce before keys commit and 16 afterward. A stale retry can change the transaction ID while the original remains queued.

**Unverified:** Runtime restart success and fixed-seed trace equality. This was a source review.

**Missing tests**

- Timely certification without a finalize vote, and late certification after a view jump.
- Over-K proposal that never delivers, and exact held-block redelivery.
- Release-time B3 with finalize packets filtered, and partial/full quota refusal.