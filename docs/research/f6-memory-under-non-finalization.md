# F6: memory under prolonged non-finalization

Research for the owner (2026-12-13), no code. The target is that a validator stays under 16 GB of RAM however long finalization stalls. The owner's four questions are answered in order, then the options are set out with their cost and risk. Commonware (CW) citations are at the pin, v2026.11.0: consensus in `vendor/commonware-consensus/src`, storage in the `commonware-storage` 2026.11.0 crate. Figures are marked **measured** or **estimated**.

## Summary

- **Three things grow while notarization runs ahead of finalization.**
  - Kestrel's store holds every executed layer above the committed block.
  - CW's state database keeps a list of all its ancestors in each layer, which is the d² term.
  - CW Simplex keeps every view above the last finalization in memory.

  A fix limited to the store cannot meet a 16 GB bound "however long".
- **A new risk: the stall can sustain itself.** Past depth 33, every certification executes d − 33 blocks again.
  - **Measured:** in a release build, that takes over 1 s at depth 64 with blocks near the cap.
  - **Inferred:** CW nullifies a view that is not certified within the certification timeout (1.5 s under load), and a node that nullified a view never votes to finalize it. Once every honest node's rebuild outlasts that timeout, no view can finalize, even after the stall's cause ends. The deadline runs from the view's start, so notarization uses part of it. With blocks near the cap this happens at about depth 60 to 100, roughly 15 to 25 s of stall at 250 ms per block.
  - The sim cannot reproduce this until 2d wires the store into it.
- **Recommendation:**
  1. **O2, keep the certified path in the cache:** cheap, and it removes the self-sustaining stall.
  2. **O1, require empty blocks deep past finality (question 3):** this bounds the store and keeps liveness, before M2.
  3. **O3 and O4, upstream to CW:** they bound the rest, and are needed before M5 for the strict target.

## 1. What pinned CW offers to bound unfinalized execution state

**Simplex: nothing above the last finalization.**
- **Retention.** `view_retention` sets how far below the finalized view rounds are kept (`simplex/config.rs:248-250`). The voter keeps every round at or above `finalized − view_retention` (`simplex/mod.rs:845-855`; `voter/state.rs:1475-1485`), and so does the batcher (`batcher/actor.rs:720-726`). Nothing bounds the rounds above the last finalization.
- **Timeouts.** The leader and certification timeouts, the skip policy and the forward policy only decide when a view is skipped.
- **The application's levers:**
  - what it proposes, so empty blocks are entirely Kestrel's choice;
  - whether it certifies. Refusing is the cap the owner rejected.

**Marshal: bounded in memory.**
- **Notarized blocks** are kept on disk, in per-epoch prunable archives, until finalization less `view_retention` (`marshal/config.rs:73-95`).
- **The shard engine** keeps a bounded window of commitment records and evicts the lowest rounds first (`marshal/coding/shards/mod.rs:14-15`).
- **What grows:** only a small in-memory set of the commitments this node certified (`marshal/core/certified.rs:17`).

**The state database (QMDB) and Merkle batches: no way to merge or flatten unapplied layers.**
- **Each layer is chained to its ancestors.** A batch is staged on its parent through weak links. Once an unapplied ancestor is dropped, merkleizing a descendant fails with `StaleBatch` (`qmdb/chain.rs:19-24`), so a block at depth d needs all d layers alive.
- **Each layer lists every unapplied ancestor.** It keeps a reference to each one's diff (`qmdb/any/batch.rs:511`) and its commitment (`bounds`, `batch.rs:2045-2046`). Merkle batches keep the same kind of list (`merkle/batch.rs:802`). These lists are the d² term.
- **Only applied layers are collapsed** (`qmdb/current/batch.rs:1024`, `trim_committed`).
- **Applying is one-way.** Nothing rewinds an applied batch, so applying unfinalized blocks to the database cannot be undone on a fork.

## 2. Can merging or flattening layers remove the quadratic term?

**Not with pinned CW.** No API merges unapplied layers, and the per-layer ancestor lists are private.

**With a CW storage patch, yes, but it does not bound memory on its own.**
- **The patch.** Each layer would point to a shared, persistent ancestor list instead of copying one. That makes the per-layer cost O(1) and removes the d² term.
- **Why merging is no alternative.** Merging the layers' operations into one batch would change the operation log, so the state root of every block above the merge would differ from its header.
- **What remains is the linear term** (measured, `rebuild_memory`). At about 13 MB a layer, 16 GB is reached at about 1,200 blocks near the cap, roughly 5 minutes at 250 ms.
- **When the d² term matters.** It is about 69 B × d², which reaches 16 GB only near d ≈ 15,000. So it matters only once blocks are small or empty, as under question 3.

**Timing, measured.** Release build, single-threaded runtime, one certification:

| Blocks | Depth | Time |
| --- | --- | --- |
| Near the cap | 32 | 0.34 s |
| Near the cap | 64 | 1.06 s |
| Small | 256 | 12 ms |
| Small | 1,024 | 155 ms |

Time grows faster than the depth, because each read walks the ancestors' diffs.

## 3. A deterministic "deep past finality → empty blocks" rule

**Rule sketch** (a protocol change: spec and owner approval first):
1. **A finalization reference.** Each block states `finalized_height`, the height of an ancestor it proves finalized. It must not decrease along the chain. When it rises, the block's body carries that ancestor's finalization; the decoding helpers 2c2 adds can read it.
2. **The empty rule.** If `height − finalized_height > K`, the block must carry no transactions.
3. **An empty block makes no state layer.** Its state root is its parent's. Only the history leaf and the header remain per block.

**Why it keeps liveness.**
- Certification is never refused, so this is not a cap.
- Empty blocks are cheap to certify, so honest nodes meet the certification deadline and their finalize votes resume as soon as the stall's cause ends. This needs O2 as well: without it, each certification still executes again every content block down to the committed one.
- The first block that carries a newer finalization brings transactions back.

**What it bounds.** Content layers are at most K. With K = 256, that is about 3.3 GB at the cap (measured per-block cost), about 64 s of blocks at 250 ms.

**Determinism.** The rule depends only on the chain and certificates. It does not depend on a node's own view of finality, so a syncing node checks it the same way.

**Risks.**
- **A Byzantine leader can cite an old finalization** to force an empty block. That is censorship, which a leader can already do.
- **It can bring a finalization into the block.** At n = 127 that is up to 315 KB.
- **Execution must verify finalizations.** It must reuse consensus's verifier, under the hard rule of one pinned verifier per scheme.

**What it does not bound.**
- Each empty block's header, history leaf and d² ancestor list in the store.
- Simplex's per-view state.

So growth slows to a few KB per view in the store, plus the consensus state below. That is not zero.

## 4. How realistic sustained notarize-without-finalize is for honest nodes

| Cause | Sustained? | Why |
| --- | --- | --- |
| Crashes or partitions only | No | With more than f of the stake unreachable, nothing notarizes. With f or less, the honest quorum finalizes. |
| Network delay right at the timeout | Briefly | More than f of the stake must time out (nullify) after voting notarize, in view after view. One finalization ends the stall. Seconds are plausible; minutes are unlikely by chance. |
| f faulty members withholding finalize votes, plus one honest member down | Indefinitely | Notarization needs any 2f + 1; finalization then needs every remaining honest member. Withholding is not slashable, so it costs the attackers nothing. That is f + 1 faults, outside the liveness guarantee, but on home PCs one member down is ordinary. For n = 7: two colluding members and one powered off. |
| Kestrel's own rebuild cost (section 2) | Indefinitely, once deep | Past depth 33, each certification executes d − 33 blocks again. Once that outlasts the certification deadline, a timed-out round nullifies (`voter/round.rs:623-626`), and a node that nullified never votes to finalize (`voter/round.rs:787`). So a stall that reaches about depth 60 to 100 with blocks near the cap keeps itself going: about 15 to 25 s at 250 ms. With small blocks it takes several thousand blocks. |

The last row is inferred from measured timings and the cited code; it has not been reproduced. A sim run in 2d, with the store wired in, can check it.

**Simplex's per-view memory** (estimated). A view's round holds:
- its votes: notarize votes from every member, and the finalize votes that arrive;
- its certificates, each about one composite signature (about 2.5 KB) per signer.

| Committee | Per view | At 4 views a second, 16 GB in |
| --- | --- | --- |
| n = 7 | tens of KB | about a day |
| n = 127 | about 1 MB | about an hour |

The sim's whole process, with seven members, the mock reporter's records and in-memory journals, grew about 1.1 MB per stalled view, against 0.6 MB per healthy view (measured). It cannot be split per member without a dedicated measurement.

## Options

| Option | What it bounds | Cost | Risk |
| --- | --- | --- | --- |
| **O1. Empty blocks deep past finality** (question 3) | The store's content layers, at K blocks | Protocol and execution: a header field or body section, a finalization check in execution, and the empty-block state rule. About 2 PRs, specs first. Fits after 2c2. | Medium. Format change; a finalization verifier in execution; choosing K. |
| **O2. Keep the certified path in the cache** | Nothing new. It ends the O(d) rebuild on every certification, so the stall cannot sustain itself. | Store only: evict side branches first and keep the path from the committed block to the newest certified one. Changes G1's Limits row. About 1 small PR. | Low. A rebuild already holds those layers at its peak, so steady memory equals today's peak. Unbounded without O1. |
| **O3. CW storage: shared ancestor lists** | The store's d² term | A patch to `commonware-storage`, which is not vendored yet, or an upstream PR. Medium to high. | Medium. Read-path performance and the correctness of a storage crate. |
| **O4. CW Simplex: bounded per-view state** | Consensus memory per stalled view: drop votes once the view's certificate exists, and keep the views further back on disk only | A consensus patch (spec F3, the model's re-scoping) or upstream. High. | High. It touches safety-relevant voter internals. |
| **O5. Spill unfinalized execution to disk, with rewind** | The store, fully | Rewind for QMDB's log, Merkle tree and bitmap. Very high. | Very high. Storage format and crash recovery; it conflicts with the finalization rule. Not recommended. |
| **O6. Raise RAM or timeouts** | Nothing | Configuration | Delays the failure. Excluded by the owner. |

**Recommended order:**
1. **O2 first, small:** it turns the self-sustaining stall back into an ordinary one.
2. **Measure.** Simplex's memory per stalled view per member at n = 7 and 127, and a stall-and-recover sim run once 2d wires the store in.
3. **O1 before M2.**
4. **O3 and O4 as upstream issues now,** with Kestrel patches only if upstream declines, before M5.

Together, O1, O2, O3 and O4 bound a validator's memory however long finalization stalls. O1 and O2 alone leave growth at Simplex's per-view state plus a few KB per view in the store (estimated): at n = 7, about a day of stall before 16 GB; at n = 127, about an hour.
