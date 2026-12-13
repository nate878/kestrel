# M1 PR 2c1b (#62): Codex findings

Prompt: `prompts/reviews/m1-pr2c1b-codex-r1.md`. Budget: measurement, docs and tests, 1 round.

## Round 1 (commit 99bbee5), verbatim

**Verdict: reject.** The sim does not measure rebuild depth, and the heap extrapolation assumes linear growth contradicted by the pinned QMDB implementation. The reported run values are **unverified** in this read-only review.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `sim/src/scenarios/m1_rebuild_depth.rs:24–40` | The count is neither actual rebuild depth nor a general upper bound. The notarization assertion can reject a valid run. | The pinned mock reporter puts notarizations, certifications, nullifications and finalizations in `certified` (`reporter.rs:133–135,190–217,247–259,294–303`). A node can lack local reports for ancestors, and its committed tip can lag finality. `sim/src/node.rs:209–224` runs a mock application without `Store`. | Sample actual rebuild depth in the coded execution harness. Check notarizations by the digest of each replayed ancestor. |
| High | `0034-unfinalized-blocks-in-marshal.md:87–90` | Two shallow samples cannot support the 9/17 GB projections. | Pinned QMDB retains a vector of diff references and a vector of commitments for each layer’s reachable ancestors (`qmdb/any/batch.rs:1519–1537,2045–2046`). Holding all layers gives quadratic metadata even with shared diffs. | Report the two samples as observations and remove the projections pending deeper measurements. |
| Medium | `0034-unfinalized-blocks-in-marshal.md:76–81` | The core argument holds for ordinary O-C6 proposals, but the cited proof skips links. | `issuance_floor`, explicit ancestry and `validate_block` check out. `state.rs:1355–1366` drains candidates, while `624–634` queues notarized rounds. Coded notarize verification checks context and shard validity before deferred full-block validation (`marshaled.rs:854–860,1000–1029`). A locally finalized parent can lack a local notarization (`round.rs:404–408,703–715`), though honest finalize voters require one (`801–808`). | Cite the context binding for embedded-context certification (`marshaled.rs:595–602`, `validation.rs:103–108`), W1’s honest non-leader argument and the finalize gate. Scope depth growth to a fixed committed tip. |
| Medium | `store/commit.rs:107–118` | The metric counts planned replay as executed, even on early rejection. | It records the entire suffix before the first `execute`. Pinned runtime registration safely shares identical keys and removes them on last drop (`telemetry/metrics/mod.rs:625–649,771–797`). | Record replay attempts as they run and remove the log’s inference about committee finality. |
| Low | `store/rebuild_memory_tests.rs:16–18,46–79` | Sound net requested-heap baseline, with narrow scope. | Inputs are already allocated. The peak includes validation, staging and eviction. The fixture is about 97% of the WAL cap. | Describe it as incremental peak heap for a near-cap fixture and assert its size range. |
| Low | `m1_rebuild_depth.rs:59–75` | RSS is whole-process, and `VmHWM` covers process lifetime. | The scenario never resets it. | Label it as lifetime RSS or reset at stall start. |

On a sequential straight chain with a fixed committed tip, eviction keeps the oldest 32. At height offset 33, zero ancestors replay. From 34 onward, `d−33` replay, and certification holds `d` total layers including cached layers and the candidate.

**Missing tests**

- Coded replay with a nullified view and commit lag.
- Metrics at 32/33 replayed ancestors, after early rejection, and on same-context reopen.
- Heap sampling beyond depth 32.

## Round 1 responses: budget spent; stopped under process rule 4

Rejected, with two Highs, on this PR's only round. No more rounds run and nothing was patched. Each finding was checked:

| # | Severity | Finding | Verified | Proposed fix, without another round if the owner agrees |
| --- | --- | --- | --- | --- |
| 1 | High | The sim's count is not rebuild depth | **Yes.** The mock reporter's `certified` set takes every certificate: notarizations, nullifications and finalizations (`reporter.rs:133-135`, `213`, `253`, `299`). In this run every counted view was also notarized (the assertion held), so 1,381 counts notarized views above the frozen finalization. That is an upper bound on depth for a node whose committed block is that finalization, not a measured rebuild. | Count `reporter.certifications` (views the node really certified) above the frozen finalization, joined over members. Drop the per-member notarization assertion. Name it an upper bound for a committed tip at that finalization. Reset VmHWM at the stall's start. The real rebuild depth comes from the store's gauge once 2d wires certification. |
| 2 | High | Two shallow samples cannot support the projections | **Yes.** Each QMDB batch keeps a reference and a commitment for every unapplied ancestor (`qmdb/any/batch.rs:1519-1520`, `2045-2046`), so memory has a d² term. Measured since in a scratch run (not committed), as incremental requested heap: ordinary blocks 0.67 MB at depth 64, 5.9 MB at 256, 74.6 MB at 1,024 and 289 MB at 2,048 (≈ 69 B × d²); capped blocks 823 MB at 64 and 1.68 GB at 128 (≈ 12.9 MB × d, the quadratic term still small). The addendum's figures (17 GB at 1,381, 9 GB at 720) match the capped-block line, but they were extrapolated. | Replace the projections with these measured points and the fitted terms. Measure ordinary blocks to 2,048 in the test, and capped blocks to 128 in an ignored test. Replace the 2.5× linearity assertion, since the growth is not linear, with an assertion on the fixture's size. |
| 3 | Medium | The proof skips links | Unverified until each added citation is checked. | Check and add the context binding (`marshaled.rs:595-602`, `validation.rs:103-108`), the honest non-leader argument and the finalize gate (`round.rs:801-808`). State that depth grows for a fixed committed tip. |
| 4 | Medium | The metric counts a planned replay, even when it is rejected early | **Yes.** `record(chain.len())` runs before the first `execute`. | Record the ancestors actually executed, after the loop, on success or rejection. The log names finalization or this node's commits lagging, not the committee. |
| 5 | Low | The heap test's scope | Yes. | Call it incremental peak heap for a fixture at about 97% of the cap, and assert that size. |
| 6 | Low | RSS is the whole process, and VmHWM covers its lifetime | Yes. | Reset at the stall's start, and label it. |

**What this changes for the owner's cap decision:**
- **The depth bound stands.** Notarized views above the last finalization reached 1,381 in 3 sim minutes.
- **The memory is measured now, not projected:**
  - capped blocks cost about 12.9 MB for every block executed again;
  - every rebuild also pays about 69 B × d².
- **The scale.** At the 250 ms target, 3 minutes is about 720 blocks: about 9.3 GB with capped blocks, and about 36 MB with ordinary ones.

## Owner's decisions on round 1 (2026-12-13)

1. Apply the proposed fixes, with no further round.
2. No certification cap: a cap can deadlock for good, since blocks past it are never certified, so no new notarization can finalize the backlog. The memory is open finding F6 (STATUS), with a validator target of under 16 GB however long finalization stalls; resolve before M2 if feasible, required before M5; M1 is not blocked. Research only, no code, for F6's options.

## Fixes applied

| # | Fix | Rules added / removed |
| --- | --- | --- |
| 1 | The sim counts `reporter.certifications` (views a member really certified), joined over members, above each member's frozen finalization, once at the stall's end. It is named a bound for a committed block at that finalization, not a measured rebuild. The per-member notarization assertion is dropped. The peak resident memory is reset when the stall starts. Result: at most 1,378 blocks; 325 MiB after the healthy minute, 1,893 MiB at the stall's end. | none |
| 2 | The addendum gives measured points and the fitted terms instead of projections. `rebuild_memory` measures ordinary blocks to depth 2,048 (15 s); `rebuild_memory_full_blocks`, ignored, measures blocks near the cap at 64 and 128. The linearity assertion is replaced by one on the fixture's size (95–100% of the cap). | none |
| 3 | The addendum adds the finalized-round case (`round.rs:404-410`, `703-715`, `801-808`), the honest non-proposer argument under W1, and the embedded-context binding at certification (`marshaled.rs:597-602`, `validation.rs:103-108`). Depth is stated for a fixed committed block. Each citation was read at the pin. | none |
| 4 | The store records the ancestors it executed, a refused one included, after the loop; the log names finalization or this node's commits lagging. Tests: `rebuild_depth_recorded` at 32 and 33 ancestors; `rebuild_depth_counts_executed_ancestors` (failed before the fix: 3 recorded, 1 executed). | none; the G1 sentence changes |
| 5 | The heap test is described as incremental peak heap, with the fixture asserted at 95–100% of the cap. | none |
| 6 | Resident memory: peak reset at the stall's start, labelled as the whole process's. | none |
