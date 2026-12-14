**Verdict: reject.**

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `node/src/block.rs:50`, P4 | Commonware can carry a body that the Kestrel header digest does not bind. | `Block::new` checks layout and context canonicality but leaves `tx_root` and `context_digest` unchecked. Commonware’s `CertifiableBlock` requires the digest to bind the context. Its trusted fetch path skips recomputing the coding root (`marshal/coding/types.rs:318–350`), so a changed transaction body can pass with the original header and context. The store then rejects certification or stops on finalized delivery. | Share the store’s body-binding checks with `Block::new`, including genesis’s empty body and zero context digest. Keep chain and execution checks in the store. |
| High | `node/src/store.rs:144,178–185`, bounded network queues | `QUEUE = 64` does not cap queued requests. | Futures MPSC gives every fresh sender one guaranteed send. Each `ask` clones a sender. Once a request is enqueued, dropping its waiting caller leaves the request queued, so repeated calls can grow the backlog while the worker is stalled. | Use Commonware’s re-exported bounded `mpsc`. Reserve capacity before cloning request payloads. |
| Medium | `node/src/store.rs:275–288,303–323` | The sim can charge for work the store skipped. | Certification suppresses only `Missing`, while `sim/src/coded/certify.rs:195–205` also suppresses `ForeignBranch` and `Height`. A delivery gap incurs a charge despite returning before execution. A repeated successful build can hit the certification cache and still charge two. | Count actual store execution under `test-utils` and pass that count to `Charge`. |

The digest for identical bytes matches the store and certificate block digest. CW checks the frame length before taking the body, and `max_encode_size` includes the maximum varint width. Genesis uses the exact consensus helper with the configured first member. Enqueued work survives caller cancellation. Verdict mapping is exact, store errors empty the slot and resolve the join handle, and dropping the receiver wakes pending callers as `Fatal`. Proof readers hold the read lock and cannot observe the store mid-write.

The fixtures preserve their behavior. Cargo’s resolved graph confirms the hook is feature-gated and execution’s new direct CW consensus dependency is test-only or `test-utils`-only. Decision 0041, K3 and D2 match the plan and owner notes. Formatting and diff checks passed. Test execution and Clippy are **unverified** because the workspace is read-only.

**Missing tests**

- Reject same-header transaction and canonical-context substitutions through CW’s trusted decode path.
- Assert the length bound fires before the body is read. The existing oversize test also passes with rejection by the inner decoder.
- Compare the complete genesis coding commitment with the consensus helper.
- Stall the worker and verify repeated caller cancellation cannot exceed queue capacity.
- Inject a WAL fault with a request queued and assert both callers receive `Fatal`, the slot is empty, and the handle resolves with the error.
- Exercise charge counts for early refusals, delivery gaps and repeated builds, and run the feature-gated test in CI.