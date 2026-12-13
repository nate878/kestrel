# M1 PR 2d3: Codex findings

Tests and measurement: 1 round. Prompt: `m1-pr2d3-codex-r1.md`.

## Round 1 (the only round)

Prompt: `m1-pr2d3-codex-r1.md`, at commit 35e7451. Output, verbatim:

**Verdict: Reject.** The certification worker can be cancelled with its Marshal request, and the leader can propose after its store refuses certification. All code changes are under `sim/`. The other changes are Markdown under `docs/` and `prompts/`.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `sim/src/coded/certify.rs:82` | Request teardown can truncate the charge and skip refusal logging. | The worker is a child of Marshal’s request task. Pinned runtime `Spawner` aborts descendants when their parent exits. Marshal drops application verification on receiver closure (`coding/marshaled.rs:486`). Simplex nullification itself leaves certification running (`voter/state.rs:643`). The slot is restored before sleep, but cancellation during a store call that suspends would leave it empty. | Queue certification on the node’s long-lived executor and await a reply. |
| High | `sim/src/coded/app.rs:125` | A refused proposal can pass the leader’s certification gate. | `propose` discards the verdict. Marshal’s proposer gate returns `Ready(true)` on durability (`application/gates.rs:247–254`). The missing-store paths also return success. | Return `None` on refusal and wait for store readiness. |
| Medium | `sim/src/coded/exec.rs:322`, `sim/src/coded/certify.rs:55` | The charge can overcount, and the ancestry cutoff can go stale. | `Store::propose` sees pending states and the committed tip. Certification also recognizes older archived commits and can reject foreign ancestry before execution (`store/commit.rs:99–112, 168–177, 310–319`). A held ancestor is a valid base while cached, but the probe releases its lock before certification. | Use the tip under the worker’s lock, retry ancestry if the base disappeared, and account for work actually attempted on refusal. |
| Medium | `sim/src/scenarios/m1_stall_recover.rs:99–118` | The assertions underprove recovery and mislabel the measurements. | Depth uses the highest **built** block and can be zero. Resume time is a polled Oracle commit. Members get another 120 seconds to reach a build-height threshold, with header equality checked at their individual tips. | Use certification and finalization events. Require positive stall progress and all members to commit the same post-lift checkpoint within 60 seconds. |
| Low | `sim/src/scenarios/m1_stall_recover.rs:51` | Rebuild output drops member identity. | Splitting at `_rebuild_depth_max` strips Commonware’s `{node=…}` label. The gauge counts replayed ancestors, excluding the candidate. RSS is whole-process `VmRSS`/`VmHWM`. | Preserve labels and zero samples. |

The builder reuses deterministic headers across members, and delivery uses the cached state if still resident. `recertify(false)` correctly detects a parent path that misses the Oracle’s committed tip. The Oracle also takes its store across awaits in cancellable callers. A reachable suspension there, the cited run results, and the RSS control comparison remain **unverified**.

**Missing tests**

- Cancel a Marshal request mid-charge and verify the store stays busy for the full charge and remains usable.
- Exercise an older committed candidate, a foreign branch, and eviction between ancestry lookup and certification.
- Refuse a leader proposal and verify Marshal receives no candidate.

## Round 1 responses

Two Highs in the harness, so the round budget (1) is spent and this goes to the owner with the fixes below, unreviewed.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | High | The certification task dies with the verification that spawned it | **Yes.** The pinned runtime aborts every descendant when a parent task ends (`commonware-runtime` 2026.11.0, `lib.rs:386`), and the store's work was spawned under the verification's context. The same held for the oracle: it took its store out across awaits, and its callers (a verification, a killed member's delivery task) can be aborted. | Each member has one worker task, started under its node with the node and ended only by its kill; verification sends it a request and awaits the answer. The oracle is an actor on the run's own context, the only task that touches its store. Test `worker_outlives_an_aborted_request` (a request aborted mid-charge: the store stays busy for the whole charge, then holds the block); it fails with the worker started under the requester. | None (sim harness). |
| 2 | High | A leader proposes a block its store refused; a store not yet open certified as success | **Yes.** | `propose` returns `None` when the leader's store refuses its block. Both verification and the worker now wait for the member's store to open instead of answering. | None. |
| 3 | Medium | The charge can overcount; the ancestry cutoff can go stale | **Yes.** `propose` sees only cached states and the committed tip, and certification refuses some blocks before executing anything. The held block the walk stopped at could be evicted before the worker ran. | The worker reads the committed tip under its own hold of the store and charges from the verdict: nothing for a block at or below the committed tip, or a refusal of its ancestry (`ForeignBranch`, `Height`) before execution; the counted blocks otherwise. A `MissingAncestry` (the held base evicted) sends the request back once, to be read down to the committed tip. | None. |
| 4 | Medium | The assertions underprove recovery and mislabel the numbers | **Yes**, in part. Equality at each member's tip does fix its chain, since headers chain by parent digest; the rest holds. | The stall must certify at least one block. Every member must commit the stall's last block, with the reference's header, within 60 s of the lift (was: another 120 s, to a threshold). The output says what is measured: a member's first commit after the lift (sampled every 100 ms), the time to that common height, and the process's VmRSS and VmHWM. | None. |
| 5 | Low | The rebuild output drops the member's label | **Yes.** | Every store's `rebuild_depth_max` sample is printed whole, labels and zeros included, and named for what it counts: ancestors executed again, the certified block not counted. | None. |

**Missing tests:**
- An aborted request mid-charge: `worker_outlives_an_aborted_request`.
- An older committed candidate, a foreign branch, and eviction between the walk and certification: not added as unit tests. The worker's outcomes for each come from the store's verdict, whose own tests cover them (`certify_refuses_foreign_branch`, `evicted_state_executed_again`).
- A refused leader proposal: not added; no honest run produces one, and `propose` now returns `None` on any refusal.

