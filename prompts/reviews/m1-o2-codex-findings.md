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
