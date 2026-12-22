**Verdict: approve with fixes.** I found no unbounded Kestrel queue, allocation, or task count. Pinned Commonware re-exports Tokio’s bounded `mpsc`: 64 queued jobs plus two builders. `WAITING` independently caps outstanding answers at 67, including completed jobs awaiting collection.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `clients.rs:228–261`, D-4 | One peer’s reply quota stalls the entire proof channel. | Both reply paths await pacing inline. At 16 replies/s, draining a backlog concentrated on one peer can delay other peers by seconds, while the shared inbound mailbox can drop arrivals. | Keep quota-delayed replies within the existing cap and continue polling other peers. |
| Medium | `proofs/frames.rs:134`, `clients.rs:286`, P5 | A proof can be sent after serving is disabled. | A builder can set `disabled` during the quota sleep, after `reply_frame`’s final check. | Recheck before sending and substitute `busy` if disabled. |
| Low | Storage P2, network C2 | The spec misstates where the request limit applies and implies per-peer queue slots. | CW queues up to the network message limit in one shared mailbox. `Ingress::admit_frame` applies 128 bytes after dequeue. | State the actual order and shared capacity. The C2 byte total holds. |
| Low | `proofs/frame_tests.rs:309` | The oversized-reply test can pass with the B1 encoding guard broken. | Its oversized finalization fails `finalized_block` before reply encoding. | Use an oversized proof with a matching finalization. |

CW’s quota check uses time alone. A disconnected or blocked peer cannot prolong the quota wait, and router and relay submission never waits. A backward wall-clock step can extend the wait.

Receive, verify, and delivery take store before admission. Propose drops admission before requesting a store write. Client read errors and builder `Halt` reach the engine’s stop, and CW supervision aborts all client descendants. Builders refuse an empty slot. Replies already built can race shutdown.

Marshal’s height lookup checks the archive, then the digest cache with a commitment match. The E2 digest comparison is correct for a valid M1 tip. Missing evidence yields `busy` when a bundle is needed. D-2 preserves deterministic ordering, consecutive accepted nonces, and block validity.

**Missing tests**

- Measure the 67-answer high-water mark under sustained load and assert another peer’s reply latency. The current test proves queue saturation and drain.
- Disable proof serving during a quota wait and require `busy`.
- Exercise real post-genesis marshal evidence for state and receipt replies. The engine test passes with an always-`None` lookup.
- Isolate transaction, verifier, and builder failures and assert engine cancellation. The verifier alone can pass the empty-slot test.
- Exhaust the channel verifier’s budget and compare unequal-size same-nonce candidates. The current tests cover one successful transfer and equal-size ranking.

Runtime test results remain **unverified** in this read-only review.