# F6 O2 (#64): Codex findings

Prompt: `prompts/reviews/m1-o2-codex-r1.md`. Budget: safety code, 3 rounds.

## Round 1 (commit 8f972d6), verbatim

**Verdict — approve with fixes.**

Against Commonware `2a4fd93`, `evict` preserves the parent closure required by `qmdb/current/batch.rs:1195–1198`. The walk descends one height per step and reaches the committed boundary. Eviction removes only off-path leaves, leaving at most 32 off-path entries. `drop_stale` keeps only descendants of the new committed tip. Refusals leave the cache alone, and G5 delivery uses `execute` directly on a miss, so it leaves a surviving certified suffix protected.

| Severity | File or rule | Issue | Evidence | Smallest fix |
| --- | --- | --- | --- | --- |
| Medium | `commit.rs:93–102`, storage Limits/G1, README, 0037 | Successful cache hits and committed rechecks skip path selection. | Certify heights 1–40, then re-certify cached height 1. Heights 2–40 remain held, leaving 39 states off the latest successful call’s path. A committed recheck likewise leaves the prior path intact. | Run eviction on successful cache hits. Define committed rechecks explicitly in the rule. Under literal latest-success semantics, they select an empty path. |
| Medium | `rebuild_memory_tests.rs:92–99`, 0037:20–36 | “Held” undercounts cache growth, and the model overstates its precision. | The baseline includes cloned inputs that `certify` frees before the held sample. The stated coefficients predict about 768 MB for the mixed row versus 755 MB reported, a 1.7% gap. Printed depth also excludes the target block. | Take the held baseline before cloning, retain a separate pre-call baseline for incremental peak, and report actual path length. Refit and qualify K as an estimate from these fixtures. |
| Medium | 0037:34, 43, storage Limits | One cold rebuild’s peak does not describe memory through commits and branch switches. | Surviving batches retain committed diffs and bitmap overlays through strong references (CW `qmdb/any/batch.rs:508–511`, `qmdb/current/batch.rs:938–942`). Switching can stage a second path before pruning the first. CW also copies bitmap layer wrappers at `current/batch.rs:1024–1043`, so shared ancestor lists alone leave quadratic allocations. | Document those lifetimes and include bitmap layering in O3’s scope. |
| Low | `rebuild.rs:19–32`, execution README:55 | The alarm still describes 32 as the cache’s total capacity. | The threshold remains 32 replayed ancestors while the protected path can be longer. | Call 32 the rebuild alarm threshold. |

Both tests would fail at height 34 under base eviction: height 33 is evicted and `certify_all` supplies no ancestry. The fork test covers switching, replay, and final drain. The rewritten `evicted_state_executed_again` covers restart, so update G1’s test attribution. Test execution and benchmark results are **unverified** in this read-only review.

**Missing tests**

- Re-certify a cached ancestor or side tip beyond 32, then exercise committed and refused calls.
- Partially commit a long path and extend its surviving tip without replay.
- Check heap after partial commit, competing commit, and branch switch.
## Round 1 responses

No High, so process rule 3 does not apply.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | Cache hits and committed rechecks skip path selection | **Yes:** the docs said "newest certified", and the code moves the path only on a certification that executes. | Kept the code and made the rule exact: the path is the newest block a certification *executed*. A hit, a committed block's recheck and a refusal leave the cache as it is. Evicting on a hit gains nothing, since a held block's path is already held; it would only drop the tip being extended. Updated the Limits row, `evict`'s doc, the README and decision 0037. `certified_path_kept_side_branches_capped` now pins a hit, a refusal and a committed recheck as no-ops. | None: wording made exact. |
| 2 | Medium | "Held" undercounts; the model overstates its precision | **Yes:** the baseline included the cloned ancestry, which `certify` frees, and the printed depth left out the certified block. | Held is now counted from before the inputs are cloned, and the path length includes the certified block. Refit: about 12.8 MB a block near the cap (was 10.8) plus 65 B × d². The mixed row is within 1.5% of the sum, and decision 0037 calls these estimates from the fixtures. K = 256 is now about 3.3 GB. | None. |
| 3 | Medium | One cold rebuild's peak does not describe commits and branch switches | **Yes.** At the pin: held batches keep strong references to ancestors' diffs (`any/batch.rs:508-511`) and bitmap layers (`current/batch.rs:938-942`). New batches reach only live ancestors (`chain.rs:224-230`). `new_batch` rebuilds the bitmap wrapper chain per child (`current/batch.rs:1210`, `:1024-1043`). | Decision 0037's Consequences now state both: memory drains as blocks commit, not at once, and a branch switch briefly holds both paths. The O3 draft (#65) now includes the bitmap term, at the pin and in `main`'s new form (a cloned `Vec` of overlays). | None: documentation. |
| 4 | Low | The alarm still calls 32 the cache's capacity | **Yes.** | The metric help, log and README now call 32 the alarm threshold. The log field is renamed `threshold`. | None. |

**Missing tests:**
- A hit, a refusal and a committed recheck: added to `certified_path_kept_side_branches_capped`.
- A partial commit, then extending the surviving tip: added. Three blocks commit, so the path left (38) is still longer than the cache, and its tip extends with no rebuild.
- Heap after a partial commit, a competing commit and a branch switch: not added as unit measurements. Decision 0037 states these lifetimes from the cited code, and 2d's stall-and-recover sim run measures the process through a stall and its recovery.

## Round 2 (commit 6f8a4bb), verbatim

**Verdict — approve with fixes.**

Cache hits, committed rechecks, and refusals safely leave the cache alone. An idle cache can retain a superseded path indefinitely. An incompatible commit drops it, and a successful execution on another branch can evict it. Later certifications can replay evicted ancestors through AP5. Eviction preserves the parent closure required by Commonware `2a4fd93` (`qmdb/current/batch.rs:1195`).

Both heap baselines match their stated meanings. The model predicts 896 MB versus 887 MB for the mixed row, a 1.0% gap, and 3.28 GB at K = d = 256. The benchmark figures and test execution are **unverified**.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
| --- | --- | --- | --- | --- |
| Medium | `0037:33,43` | The fixture estimate reads as a bound. | K uses leaders’ local finalized heights. Byzantine leaders can still add full blocks after M2 and O3. | Scope 3.3 GB to 256 near-cap fixture blocks on one path. Keep F6 open after M2 and O3. |
| Medium | `0037:43–45` | Lifetime descriptions overstate what the cold peak measures. | At the pin, surviving batches retain committed diffs and bitmap overlays (`any/batch.rs:508`, `current/batch.rs:938`). New batches skip dropped ancestors and trim committed overlays (`chain.rs:224`, `current/batch.rs:1024`). Switches stage both suffixes, sharing their prefix and using temporary execution memory. | Describe release when the last reference drops and qualify the switch peak. |
| Low | `commit.rs:208`, `mod.rs:364`, storage Limits | The documented upper bound holds, but the effective eviction target is stricter and some comments still say “newest certified.” | Eviction stops at 32 **total** or the protected path alone. The test expects 30 off-path states with a two-block path. | Document the actual stopping rule and use “newest block a certification executed” consistently. |

The test checks extension, switching, replay, and drain. The refusal only exercises admission, and it shares the hit’s postcondition. Old eviction fails at height 34. If restored only after the partial commit, it would also fail the suffix assertion.

**Missing tests**

- Assert the hit independently, then refuse a competing certification after staging an ancestor.
- Measure heap across partial commit, competing commit, and branch switch.
## Round 2 responses

No High.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | The fixture estimate reads as a bound | **Yes.** | Decision 0037 scopes 3.3 GB to 256 near-cap fixture blocks on one path. A new Consequences bullet says F6 stays open after M2's rule and O3: Byzantine leaders' blocks until O1, and Simplex's per-view state until O4. | None. |
| 2 | Medium | The lifetime text overstates what was measured | **Yes.** | Rewritten: memory is released as the last reference to a block drops. New batches skip dropped ancestors and trim committed overlays, while held batches keep strong references. A switch's peak is the old path plus the new suffix, which share their prefix, plus one block's execution memory. | None. |
| 3 | Low | The stopping rule and "newest certified" wording | **Yes:** eviction stops at 32 in all, the path included, or at the path alone. | `evict`'s doc, `MAX_EXECUTED`'s doc, the `pending` field, the Limits row, the README and decision 0037 now state that rule and say "newest block a certification executed". | None. |

**Missing tests:**
- The hit is asserted on its own, and a new step refuses a block after its evicted ancestors were executed again (`StateRoot`): the cache is unchanged.
- Heap across a partial commit, a competing commit and a branch switch: as in round 1, stated in decision 0037 from the cited code; 2d's stall-and-recover run measures the process.

## Round 3 (last of 3)

Prompt: `m1-o2-codex-r3.md`. Output, verbatim:

**Verdict: approve with fixes.**

Both diffs preserve the parent closure required by Commonware `2a4fd93`. The stopping rule matches `evict`, `MAX_EXECUTED`, `pending`, storage’s Limits row, and the README. Decision 0037 correctly keeps F6 open after M2 and O3. Its reference-lifetime description matches the pin.

The test checks the cache immediately after the hit. The refusal reaches `StateRoot` after replaying heights 32–40, then checks that the cache is unchanged. Test execution and benchmark figures are **unverified**. The read-only filesystem blocked the test build.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
| --- | --- | --- | --- | --- |
| Medium | `0037:33`, `STATUS.md:610` | The 3.3 GB fixture estimate still reads as a maximum for honest blocks. | M2 uses the proposer’s locally known finalized height. G1 measures from the store’s committed height, which can lag under AP5. | End the sentence at the single-path fixture estimate and use the same scope in STATUS. |
| Medium | `0037:46` | The branch-switch peak omits live allocations. | `certify` holds the old cache, including any off-path entries, alongside replay inputs and staged states. Eviction then allocates its working sets. At the pin, shared prefix overlays still get fresh wrappers per child (`qmdb/current/batch.rs:1024–1043`). | Describe the overlap and name the extra allocations. Leave the peak unquantified. |
| Medium | `commit.rs:189–208` | Every straight-chain extension above 32 walks and indexes the entire cache even when there are no eviction candidates. | At depth d, eviction adds O(d log d) work and O(d) scratch space to each such certification. Timing impact is **unverified**. | Return early when the pending count equals the protected path length, using the parent-closure invariant. |
| Low | `rebuild.rs:3`, `cache_tests.rs:1–2` | Comments still say “newest certified,” and the test header gives the looser off-path bound. | Cache hits leave the selected path alone. | Use the wording from `evict`. |

**Missing tests**

- Measure peak and retained heap across a branch switch, partial commit, and competing commit.
- Measure successive certifications on a long straight chain.
## Round 3 responses

No High. The round budget is spent: no further round.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | The 3.3 GB estimate still reads as a maximum for honest blocks | **Yes.** M2's rule counts from the proposer's locally known finalized height, while G1's path starts at the store's committed block, which can lag it (AP5). | Decision 0037's Content line ends at the single-path fixture estimate; STATUS uses the same scope. | None. |
| 2 | Medium | The branch-switch peak omits live allocations | **Yes:** the old path and anything off it stay held while the new suffix executes, eviction then builds its working sets, and at the pin each child gets fresh wrappers over shared bitmap overlays. | Decision 0037 names these allocations and leaves the peak unmeasured. | None. |
| 3 | Medium | A straight-chain extension past 32 builds eviction's working sets for nothing | **Yes:** with every cached block on the path, `evict` built the path set, the child counts and an empty leaf set each time. | `evict` first counts the path by walking it, with no allocation. If the count equals the cache's size, then by the parent closure every cached block is on the path, and it returns. Behaviour is unchanged; the existing cache tests pass. | None. |
| 4 | Low | "Newest certified" left in two comments | **Yes.** | `rebuild.rs` and `cache_tests.rs` now use `evict`'s wording. | None. |

**Missing tests:** the heap across a branch switch, a partial commit and a competing commit, and successive certifications on a long straight chain, belong to 2d's stall-and-recover sim run, which measures the process.
