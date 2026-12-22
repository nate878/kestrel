**Verdict: reject.** This is the second consecutive High in the store queue. `CLAUDE.md` calls for stopping patch iterations and taking the shutdown design back to the owner.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [store.rs:154](/home/nate/kestrel-wt/pr6a/crates/node/src/store.rs:154) | A caller can hang after a fatal store error. | Tokio 1.54.1’s `Permit::send` can enqueue after `Rx::drop` closes and drains the queue. The late request retains its oneshot sender while the caller awaits the reply and keeps the channel alive. | On fatal exit, close and drain the receiver through `recv()` before returning the error. |
| Medium | [block.rs:59](/home/nate/kestrel-wt/pr6a/crates/node/src/block.rs:59) | Both genesis entry points admit malformed genesis bodies. | `bind_body` accepts an empty context with a nonzero context digest and a nonempty transaction list with a matching root. Protocol specifies zero and the empty root. | Enforce both in the node’s height-zero branch, preserving store `bind` behavior. Remove the redundant context-emptiness check. |
| Medium | [store.rs:314](/home/nate/kestrel-wt/pr6a/crates/node/src/store.rs:314) | Charge differs from the old sim and D-2 on edge cases. | A cached rebuild charges two for one execution. A committed certification target can charge for supplied ancestry above the tip. The old sim explicitly returned zero for that target. | Restore the committed-target guard and count build execution and certification separately. |
| Low | [store.rs:187](/home/nate/kestrel-wt/pr6a/crates/node/src/store.rs:187) | README overstates what reservation protects. | Certification clones ancestry before reserving. The worker also returns `Ok(())` when all senders close. | Move clones inside the request closure and document clean shutdown. |

CW fetch, shard reconstruction, and archive decode all reach `Block::new`. Store binding preserves `ChainId → TxRoot → ContextDigest`; repeated checks use identical bytes and rules. Tokio caps queued requests and permits together at 64, plus one active request. Cancellation while reserving releases capacity. The queue test can pass without saturation. The stop test covers already-enqueued replies.

**Missing tests**

- Hold a permit across fatal shutdown and verify the caller receives `Fatal`.
- Assert exact saturation and recovery after cancellation.
- Reject body substitutions through framed decode and malformed genesis through both entry points.
- Cover early refusals, committed targets with extra ancestry, and cached rebuild charges.

Formatting and diff checks passed. Test execution and Clippy are **unverified** in the read-only workspace.