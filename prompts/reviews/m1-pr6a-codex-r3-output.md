**Verdict: reject.** The lock handoff satisfies requirement 2. The claimed caller bound does not hold for Commonware’s coded verification path. Keep the owner’s per-request task design and bound its callers before wiring it to the network.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `CLAUDE.md` network-input rule, `store.rs:170`, findings:31 | The write-lock waiters inherit an unbounded verification backlog. | `coding/marshaled.rs:1004–1013` keeps deferred verification alive after Simplex drops its receiver. Gates span rounds without a capacity limit (`application/gates.rs:97–103,194–203`). A finality stall can leave callbacks from successive views waiting on the store. Marshal’s `max_pending_acks` bounds deliveries only (`core/actor.rs:1934–1958`). The 6b wiring and ancestry allocation bound are **unverified**. | Bound deferred verification at caller admission, before creating tasks that can wait on the store. |
| Medium | `docs/spec/execution.md:154` | AP3 still requires one task that never waits. | `store.rs:170–181` waits for the lock and spawns one task per admitted request. | Update AP3 to describe serialized writes under the node’s context. |
| Low | `crates/node/README.md:43`, decision 0041 D-2 | The docs overstate immediate failure and charge coverage. | Later calls still acquire the lock. `Charge` runs only for positive deltas on nonfatal requests. | State both conditions. STATUS matches the redesign. |

There’s no suspension between lock acquisition and spawn. Pinned CW derives supervision from the stored context, and a dropped answer leaves the work running. The guard excludes readers throughout. On a store error, the sender is taken once, and waiting callers that remain polled get `Fatal`. A panic can leave the slot empty without that signal. CW stops the runtime independently with `catch_panics` off.

Genesis enforces empty context and transactions, the empty transaction root, and zero context digest through marshal’s decode path. Each ledger entry increments once, with no production behavior change. The counter is absent from release builds with `test-utils` disabled.

**Missing tests**

- Stall finality and hold the store while asserting a fixed bound on live verification callers.
- Queue multiple writers before a fatal error and assert each resolves.

The four named tests have distinct regression assertions. Six store tests passed in a cached binary. Its genesis failure predates the final `block.rs` edit. HEAD test and Clippy results are **unverified**.