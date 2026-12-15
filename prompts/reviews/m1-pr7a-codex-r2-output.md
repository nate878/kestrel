**Verdict: reject.** D-4 bounds the number of held replies, but a held reply can retry without bound. The round 1 changes let other clients proceed during quota waits when capacity remains and re-check P5 before each send attempt.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [clients.rs:295](/home/nate/kestrel-wt/pr7a/crates/node/src/clients.rs:295) · network-input hard rule | A held reply can retry indefinitely. | Fresh replies call `check` even when that peer has older replies waiting. Tokio rounds timer deadlines up, so a fresh reply can repeatedly take the token before the held reply wakes. Each denial schedules another attempt without a limit. | Serve held replies FIFO per peer and cap retries. |
| Medium | [clients.rs:282](/home/nate/kestrel-wt/pr7a/crates/node/src/clients.rs:282) | One marshal lookup stalls the entire proof channel. | The event loop awaits `reply_frame` inline. Marshal awaits the archive read in `GetFinalization`, so immediate answers and already-due replies wait behind it. | Poll reply assembly within the existing `WAITING` budget and give the lookup a timeout that returns `busy`. |
| Low | [clients.rs:291](/home/nate/kestrel-wt/pr7a/crates/node/src/clients.rs:291) | A previously built proof can be sent after the store slot becomes empty. | The send checks P5 only. Builders refuse fresh reads from an empty slot, but engine cancellation follows asynchronously. | Check that the store slot is populated under a read guard through the send. |
| Low | [Network C2](/home/nate/kestrel-wt/pr7a/docs/spec/network.md:55) | C2 implies per-peer queue slots. | Pinned CW `authenticated/channels.rs` allocates one shared mailbox per channel. One peer can occupy multiple slots. The 211,556,352-byte total holds. | State the shared capacity. |

CW uses Tokio’s exact-capacity MPSC, so the 64 queued jobs, two builders and 67 combined waiting and paced entries are bounded. Disconnects and blocks do not extend the keyed quota wait. Lock order, fatal-stop propagation and engine descendant cancellation check out. Marshal’s height lookup and the E2 digest comparison are correct. Missing evidence returns `busy`. D-2 preserves deterministic nonce ordering and leaves validation unchanged.

**Missing tests**

- Saturate held replies while traffic continues. `answers_in_flight_bounded` still passes with the `WAITING` gate removed.
- Stall one finalization lookup and verify another client’s ready reply leaves.
- Isolate transaction, verifier and builder failures. The current stop assertion can be satisfied by the verifier alone.
- Exercise empty-queue sleep and budget exhaustion through the channel. One successful transfer proves neither.
- Verify post-genesis state and receipt bundles from real marshal evidence. The Y6 and P5 unit tests cover missing and mismatched evidence.
- Use unequal-size same-nonce candidates whose absolute-tip and tip-per-byte rankings disagree.

Test execution is **unverified**.