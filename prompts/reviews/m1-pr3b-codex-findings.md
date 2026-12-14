# M1 PR 3b: Codex findings

Safety code: 3 rounds at most. Prompts: `m1-pr3b-codex-r1.md` and later rounds.

## Round 1

Prompt: `m1-pr3b-codex-r1.md`, at commit 755f112. Reviewer: Codex CLI 0.172.0 (`codex exec -s read-only`, run locally; tests not run, read-only sandbox). Output, verbatim:

**Verdict: approve with fixes.**

Every block `build` returns passes the same `Store::certify` entry point a verifier uses. A cache hit binds the bytes and reuses prior certification. The builder uses the verifier’s V2 walk, and its byte accounting matches P1 exactly. I found no clock, floating-point arithmetic, hash-map iteration affecting output, or reachable indexing panic in the new path. `Order` offers each pool entry once, keeps each sender’s entries in `(nonce, arrival)` order, and its `u64 × u64` products fit in `u128`.

`push` leaves the overlay, receipts, and tip sum unchanged on both error paths. The refactor preserves the old verdicts and rejection indices on healthy state apart from the documented precedence. The corruption case below changes the outer verdict too.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [execute.rs:252](/home/nate/kestrel-wt/pr3b/crates/execution/src/ledger/execute.rs:252) | Tip overflow can suppress a fatal state fault | Old `execute` propagated `apply`’s outer error before checking the sum. The new early return can bypass a corrupt sender record or a pinned QMDB read error. | Compute the sum first, propagate state errors from transfer checks, then give overflow precedence over transaction refusals before any writes. |
| Medium | [order.rs:45](/home/nate/kestrel-wt/pr3b/crates/execution/src/ledger/order.rs:45) | Builder work and scratch space scale with the entire slice | `Order::new` groups and sorts every entry before either block cap applies. Network T5 specifies 10,000 entries, but enforcement at this boundary is unverified pending PR 4. | Enforce the shared T5 count cap before constructing `Order`, or accept a pool view that guarantees it. |
| Low | [build.rs:107](/home/nate/kestrel-wt/pr3b/crates/execution/src/store/build.rs:107) | Raw context is hashed and copied before its length is checked | Pinned Simplex decodes fixed fields and rejects trailing bytes, but that happens after `to_vec()`. | Reject lengths above `CONTEXT_MAX` before hashing or copying. |
| Low | [order.rs:13](/home/nate/kestrel-wt/pr3b/crates/execution/src/ledger/order.rs:13) | `Ord` and derived `Eq` disagree | Equal ratios and equal arrival compare equal even with different fields. Unique arrivals prevent this within one iterator. | Add field tie-breakers after arrival. |

The README and STATUS match the build flow. BP2’s cited tests cover representative paths, but the gaps below remain. Test execution is **unverified** because Cargo could not create its target directory on the read-only filesystem.

**Missing tests**

- Lower raw tip wins on tip per byte, and equal ratios at different lengths break by arrival.
- An oversized head stops selection even when a later smaller transaction would fit.
- Build on a cached parent using its staged state, with expired and sibling `recent` references skipped.
- A parent below the committed tip returns `MissingAncestry`.
- Tip-sum overflow preserves `push` state and still propagates a fatal read or corruption error.
### Responses

| # | Severity | Finding | Verified? | Action | Rules |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | The tip-sum check can hide a fatal state fault | **Yes.** `push` returned `Overflow` before `apply` read the sender's records, where the old `execute` propagated their corruption. | Test first: `corrupt_or_stale_state_is_an_error` adds a corrupt sender whose tip overflows the block's sum. It was red (an `Overflow` refusal) and is now green (`Error::Corrupt`). `apply` takes the running tip sum and checks it after every read and check, just before its writes. The verdicts now equal the old code's exactly, so 3b's documented precedence change is gone. | None added. The check moved. |
| 2 | Medium | The builder's work scales with the whole slice | True of `Order::new`: grouping and sorting is O(n log n) in the slice. The slice is the node's pool, which network T5 bounds to 10,000 transactions; T5 is PR 4's. | No cap in `build`: a second cap would duplicate T5's rule (process rule 2). `build`'s doc and the README name T5 as the bound, and STATUS carries it to PR 4: the pool `build` is given is T5's. | None. |
| 3 | Low | Context bytes are hashed and copied before their length is checked | True. The context is the node's own Simplex encoding (at most 1,474 bytes, protocol `CONTEXT_MAX`), not peer input, and `Block::encode` refuses an oversized one before anything is returned. | No change. | None. |
| 4 | Low | `Ord` and the derived `Eq` disagree | True in principle: arrivals are unique within one pool, but the trait contract should hold anyway. | `Head`'s `cmp` breaks ties on its remaining fields after arrival. | None. |

Missing tests:
- **The lower raw tip that wins on tip per byte, and equal ratios at different lengths by arrival:** added to `order_by_tip_per_byte`.
- **A cached parent's staged state, with an expired and a sibling `recent` skipped:** `builds_on_a_cached_parent`, added.
- **A parent below the committed tip is `MissingAncestry`:** added to `builder_needs_a_held_parent`.
- **The tip-sum overflow's state and fatal errors:** finding 1's test.
- **An oversized head stops selection while a later smaller transaction would fit:** not added. BP2 says the builder stops at `BLOCK_MAX`, and `builder_stops_at_block_limits` proves the stop at the boundary.

## Round 2

Prompt: `m1-pr3b-codex-r2.md`, at commit 44e2085 (its prompt committed on top). Output, verbatim:

**Verdict — approve with fixes.**

`execute` preserves the base revision’s verdicts, rejection indices, and errors, including corrupt records and stale QMDB reads. The payout is checked first, and each transfer’s fallible reads and checks still precede the aggregate tip check. Final payout overflow still reports the transaction count. Both `push` error paths leave the overlay, receipts, and tip sum unchanged. I verified the staged-read behavior in Commonware `2a4fd93`’s `MerkleizedBatch::get`.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | [execute_tests.rs:328](/home/nate/kestrel-wt/pr3b/crates/execution/src/ledger/execute_tests.rs:328) | Tip-sum overflow atomicity lacks a direct regression test. | The new test verifies corruption takes precedence, then `execute` discards the accumulator. It never reaches the aggregate tip-overflow branch or inspects a failed `push`’s state. | Add a direct `push` test with two individually affordable tips whose sum overflows. Compare the overlay, receipts, and tip sum before and after the refusal. |

Returned bytes pass the verifier’s `Store::certify` path, with body binding before cache reuse. The builder shares the V2 walk, matches the wire byte accounting, and uses deterministic integer ordering. I found no reachable panic in the new paths. The pinned Simplex source confirms proposals receive a typed context with a bounded encoding.

**Unverified:** PR 4’s T5 enforcement at the builder call site. Test execution is also unverified because Cargo could not create its target directory in the read-only checkout.
### Responses

| # | Severity | Finding | Verified? | Action |
| --- | --- | --- | --- | --- |
| 1 | Low | No direct test that a tip-sum overflow leaves `push`'s state unchanged | Yes. | `refused_push_changes_nothing` added. Two senders each afford a tip of 2⁶³, whose sum overflows. The refused `push` is followed by a valid one, and the finished block equals `execute` without the refused transaction. |

Round 2 has no High and no Medium, so there is no round 3 (the owner's process rules). T5's enforcement at the call site is PR 4's, carried in STATUS.
