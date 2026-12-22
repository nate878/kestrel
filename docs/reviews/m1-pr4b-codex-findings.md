# M1 PR 4b: Codex findings

Safety code: 3 rounds at most. Prompts: `m1-pr4b-codex-r1.md` and later rounds.

## Round 1

Prompt: `m1-pr4b-codex-r1.md`, at commit 1918282 (its prompt committed on top). Reviewer: Codex CLI 0.172.0 (`codex exec -s read-only`, run locally; tests not run, read-only sandbox). Output, verbatim:

**Verdict: approve with fixes.** T2’s receive order, cache insertion after enqueue, combined sender count, and both queue caps match the spec. Round robin serves every queued peer in M1’s fixed peer set. `apply` preserves the base verdicts and error order, and admission shares its V4/V5 check, including supplied keys. The digest index is updated with the committed links on push, trim, and reopen. Account corruption propagates as an outer store error.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [admission.rs:77](/home/nate/kestrel-wt/pr4b/crates/node/src/pool/admission.rs:77) · T3 | The shared limiter can permit 3,999 checks in one second. | Pinned Commonware wraps Governor’s direct limiter. Governor 0.10.4 `quota.rs:68–75` permits 2,000 immediately and replenishes one every 500 µs. The test checks exhaustion at one instant and resumes a full second later. | Set the Governor burst to one and test with subsecond clock advances. |
| Medium | [admission.rs:114](/home/nate/kestrel-wt/pr4b/crates/node/src/pool/admission.rs:114), [admission.rs:152](/home/nate/kestrel-wt/pr4b/crates/node/src/pool/admission.rs:152) | Admission can verify a transaction again while the pool still holds it. | With a stalled tip, the verified-ID cache can expire while the pool entry remains eligible. A resubmission reaches `authorize` before `Pool::insert` reports `Duplicate`. | Check `Pool::contains` alongside the verified-ID cache at receive and dequeue. |
| Low | [admission_tests.rs:358](/home/nate/kestrel-wt/pr4b/crates/node/src/pool/admission_tests.rs:358) | The out-of-order test stops short of the approved builder check. | It calls `Order::new` directly on the candidates. | Call `Store::build` and assert inclusion and order in the built block. |
| Low | [node README:5](/home/nate/kestrel-wt/pr4b/crates/node/README.md:5), [execution README:75](/home/nate/kestrel-wt/pr4b/crates/execution/README.md:75) | Two README claims are stale. | The node README says the network spec is unwritten. The execution README’s index memory estimate covers the links alone. STATUS and the carried PR 6/7 requirements match the wiring plan. | Remove the stale qualifier and update or scope the estimate. |

**Missing tests**

- Exercise the shared budget across subsecond intervals and reject a copy whose ID expired from the cache while still pooled.
- At 63 queued plus one pooled, reject another transaction from that sender. Retry the same envelope after a global-full drop frees a slot.
- Verify a valid supplied-key first send, a mismatched supplied key, and malformed stored records returning `Error::Corrupt`.
- Query a certified child before and after delivery. The existing lookup test covers trim and reopen.

**Unverified:** Test and Clippy results. The read-only filesystem blocked the test build. No input-reachable panic was established. Pinned QMDB has an `unreachable!` in `any/db.rs:383–386`, and disk-input reachability of that branch remains unverified.
### Responses

| # | Severity | Finding | Verified? | Action | Rules |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | The limiter allows about 4,000 checks in one second | **Yes.** Governor's default burst equals the rate (`quota.rs:68–75`). | Test first: `verification_budget` requires a third immediate check to wait, and between 1,998 and 2,002 checks in a simulated second (red under the old quota). A burst of 1 (Codex's fix) measured 1,000 a second: the deterministic runtime's timer, like Tokio's, wakes a waiting verifier once a millisecond, when two checks are due. `CHECK_BURST` = 2 keeps 2,000 a second, with at most 2,002 in any second. | None added. `CHECK_BURST` is the quota's parameter. |
| 2 | Medium | A pooled transaction can be checked again once its cache entry expires | **Yes.** | Test first: `invalid_copy_cannot_displace_valid` waits 601 s, then sends a copy, which is dropped as `Verified` (red, then green). "Verified" means the verified-ID cache or the pool, at `receive` and at dequeue. | None. D-3's check now also looks at the pool. |
| 3 | Low | The out-of-order test stops before `Store::build` | True. `Store::build` needs a real genesis (`Chain::of`), and these node tests run on executed fixtures (D-3). The test runs `Order`, the exact order `build` uses. The full path is `m1_transfers_finalize` (PR 6). | No change. |
| 4 | Low | Two README claims are stale | Yes. | The node README names the network spec, and the execution README counts the digest map's memory. | None. |

Missing tests:
- **Sub-second budget, and an ID expired from the cache but still pooled:** added (findings 1 and 2).
- **63 queued plus one pooled from one sender, and a retry of an envelope dropped at a full queue:** added.
- **Corrupt stored records:** `corrupt_records_stop_the_node` (a leaf claiming keys that are not stored is `Error::Corrupt`). The ledger's own tests cover V4's supplied-key cases through the same `authorize` (`first_send_keys_must_hash_to_sender`, `keys_only_once`).
- **A certified child before and after delivery:** added to `committed_recent_by_digest`.

## Round 2

Prompt: `m1-pr4b-codex-r2.md`, at commit e963c16 (its prompt committed on top). Output, verbatim:

**Verdict — approve with fixes.** Burst 2 is appropriate for a sustained rate of 2,000 checks per second when the verifier wakes every 1 ms. Governor replenishes one permit every 500 µs and can grant two together. Its bound is 2,001 grants in a half-open second of limiter time, or 2,002 counting both endpoints. The production clock prevents that from being a hard bound on elapsed time.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [admission.rs:79](/home/nate/kestrel-wt/pr4b/crates/node/src/pool/admission.rs:79) · T3 | The 2,002 elapsed-second bound can fail. | Commonware `2a4fd93`, `runtime/src/tokio/runtime.rs:706–712,740–745`, drives Governor with `SystemTime::now()`. A forward clock step can refill the burst before the corresponding elapsed time passes. Governor 0.10.4 `gcra.rs:112–125` accounts for clock time. | Use Governor with a monotonic production clock and simulated time in tests. State the sustained rate and burst explicitly in T3. |
| Low | [admission_tests.rs:303](/home/nate/kestrel-wt/pr4b/crates/node/src/pool/admission_tests.rs:303) | The pool fallback at dequeue lacks regression coverage. | The forged copy is processed first. The post-expiry assertion exercises `receive` only. | Queue a copy behind the valid transaction, expire its verified-cache entry, and assert `Stale(Verified)` at dequeue. |
| Low | [admission_tests.rs:429](/home/nate/kestrel-wt/pr4b/crates/node/src/pool/admission_tests.rs:429) | Round 1’s builder check remains open. | The test calls `Order::new` directly. | Assert inclusion and nonce order through `Store::build` in the planned PR 6 scenario. |

The pool check closes the re-check at both entry points while the transaction remains pooled. T2’s order, the 4,096/256 queue caps, round robin across M1’s fixed peers, `authorize`’s error order, and the digest map’s commit, trim, and rebuild paths checked out. The README corrections are in place.

**Unverified:** Test and Clippy results. The read-only filesystem blocked Cargo’s build. No new input-reachable panic was established. Disk-input reachability of Commonware QMDB’s `any/db.rs:386` assertion remains unverified.
### Responses

| # | Severity | Finding | Verified? | Action |
| --- | --- | --- | --- | --- |
| 1 | Medium | A forward clock step can refill the budget early | True: the pinned runtime drives Governor with `SystemTime::now()`. This is 4a round 2's finding 1 again: Commonware's only clock is wall time, every Kestrel timer uses it, and AP4 pauses the node on a clock jump. A step forward grants at most one extra burst (2 checks) per step. | **No change, for the owner**, together with 4a round 2's finding 1 (a monotonic source would be a new mechanism). |
| 2 | Low | No dequeue regression for the pool fallback | Yes. | `pooled_copy_dropped_at_dequeue` added: a copy queued behind the valid transaction is `Stale(Verified)` after the ID's cache entry expires. It fails without the pool lookup. |
| 3 | Low | The builder check through `Store::build` is still open | As in round 1: it needs a real genesis. | Carried to PR 6: `m1_transfers_finalize` sends one sender's nonces out of order and checks their order in the built blocks. |

Round 2 changes no behaviour and finds no High, so there is no round 3 (the owner's process rules).
