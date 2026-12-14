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
