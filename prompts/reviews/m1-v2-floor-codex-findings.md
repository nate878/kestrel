# V2 retention floor: Codex findings

Safety code: 3 rounds at most. Prompts: `m1-v2-floor-codex-r1.md` and later rounds.

## Round 1

Prompt: `m1-v2-floor-codex-r1.md`, at commit 4158ea1. Output, verbatim:

**Verdict: Approve with fixes.**

For stores created or handed over under this change, the V2 floor holds. Pruning rounds down, so `s ≤ b ≤ tip.saturating_sub(12_000)`. The `SPAN_MAX` lower bound fits below that upper bound, including near genesis, where `b = 0`. Pinned Commonware’s `archive/prunable/storage.rs:595` removes only sections below the rounded boundary. G4 checks continuity from the durable floor through the tip. A completed handover backfills `b..=X`, and the first new block can read no lower than `X + 1 − 12,000`, bounded by genesis. This also preserves G5’s redelivery window, the tip’s parent, and Y2’s non-empty history suffix for `X > 0`.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [recover.rs:264](crates/execution/src/store/recover.rs:264), G4 | G4 can publish a compatible directory whose prior retention left too few headers. | At `h = PRUNE_PERIOD + 4`, the old prune could persist `floor = PRUNE_PERIOD` and delete older sections. G4 accepts that contiguous suffix, and the new prune cannot restore it. A valid transaction in `h + 1` referencing `PRUNE_PERIOD − 1` can then hit `Error::Corrupt`. The old in-tree production binaries had no prune or handover caller. | Check the kept-window bound before publication and require resync for an incompatible floor. Preserve the explicit four-height mode for fixtures and update G4. |
| Low | [storage.md:222](docs/spec/storage.md:222), [README.md:65](crates/execution/README.md:65), [STATUS.md:5](docs/STATUS.md:5) | The docs overstate feature exclusion. | `for_tests` uses `cfg(any(test, feature = "test-utils"))`. The private field leaves `Kept::V2` as the sole safe constructor in normal feature-free builds. The CI guard covers per-package node and CLI builds, which resolved feature-free locally. Explicitly enabling the feature exposes the constructor. | Describe unit-test availability and scope the release claim to the guarded builds. Update `Retention`’s stale G5-only rustdoc. |

**Missing tests**

- Prune across a period boundary with `Kept::V2`, interrupt after persisting the floor, then reopen and exercise the oldest required V2 header.
- Open a directory with a valid old four-height floor and verify it requires resync before publication.
- Complete handover at the exact V2 boundary and execute `X + 1` at 50 ms spacing with a transaction referencing its oldest eligible ancestor. Also check near-genesis handover accepts only `b = 0`.

The two named tests cover clamp arithmetic and `begin` admission. Archive survival and post-activation execution remain untested by them. Test execution is **unverified** because Cargo could not create its target directory on the read-only filesystem.

## Round 1 responses

No High.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | G4 can open a directory an older retention pruned too shallow | **Yes.** A directory pruned under the 4-height window keeps a contiguous suffix G4 accepts, and the new prune cannot restore what it removed. No production binary pruned yet, but a test or devnet directory could exist. | Storage format version 2 → 3: any directory written under the older window has the old configuration ID and is refused at open, before any database opens, then recreated (G4's existing mechanism). `pre_archive_directory_refused` now also refuses the previous ID (it failed before the bump). The `state-genesis-root.json` vector's configuration ID is regenerated. | **None added:** the format version's existing rule covers it. A G4 check of the floor against the window would add one, and would need the window at `open` too. |
| 2 | Low | The docs overstate where `Kept::for_tests` is excluded | **Yes:** it exists in unit tests and under `test-utils`; the CI guard covers the node's and the CLI's release builds. | Storage R3, the README, STATUS and `for_tests`'s rustdoc say exactly that. `Retention`'s rustdoc names the `Kept` window. | None. |

**Missing tests:**
- An old four-height directory refused before publication: `pre_archive_directory_refused` (the previous configuration ID).
- Near genesis, a handover accepts only b = 0: added to `handover_keeps_v2_window`.
- A prune across a period boundary under `Kept::V2`, interrupted and reopened, then the oldest V2 header read: not added. It needs more than 12,000 blocks. The window is the clamp `retention_keeps_v2_window` proves, and the interrupted-prune mechanics are `interrupted_prune_reopens`'s, unchanged.
- A completed handover at the exact boundary, then X + 1 naming its oldest eligible ancestor: PR 8's state sync (`m1_state_sync`).

## Round 2

Prompt: `m1-v2-floor-codex-r2.md`, at commit 923f039. Output, verbatim:

**Verdict — Approve with fixes.**

For stores created and maintained with `Kept::V2`, the floor holds through pruning, interrupted-prune recovery, and handover. The `SPAN_MAX` lower bound fits below the V2 upper bound, and period rounding gives `s ≤ b ≤ tip.saturating_sub(12_000)`. Pinned Commonware `2a4fd93` removes only sections below the rounded boundary (`archive/prunable/storage.rs:595`), and G4 checks continuity from the durable floor through the tip. Handover fills `b..=X`. The next block’s deepest possible read is `max(0, X + 1 − 12,000)`. This preserves G5 redelivery, the tip’s parent, and Y2’s non-empty range for `X > 0`.

Round 1’s v2-directory case is fixed. `Store::open` reads and may resync the configuration metadata, then rejects the old ID before opening any data store or publishing. I recomputed both IDs and verified the old test constant and new genesis vector. An unfinished v2 handover’s marker is stale, so its partitions are discarded unread. Sync offers and serving carry no storage configuration ID. The node and CLI resolve without `test-utils`, and the constructor docs now match the unit-test and feature gates.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [recover.rs:264](crates/execution/src/store/recover.rs:264), G4 | A feature-free build can publish a shallow v3 directory. | A build with `test-utils` can finish a handover at `X = 5`, `b = 1` with `Kept::for_tests(4)`. It writes the same v3 ID. Feature-free G4 accepts the contiguous suffix `1..=5`, then block 6 can hit corruption while looking up an eligible genesis reference. | In feature-free G4, reject a floor above `h.saturating_sub(RECENT_HEIGHTS)` before publication and require resync. |
| Low | [storage.md:68](docs/spec/storage.md:68), [Y5](docs/spec/storage.md:285) | Two normative references are stale. | The configuration ID definition still says version 2, and Y5 still calls the two-argument `retention`. | Document version 3 and pass `Kept::V2` in Y5. |

**Missing tests**

- Open a shallow v3 directory written with `test-utils` in a feature-free build and verify refusal before publication.
- Interrupt a V2 prune after persisting a rounded floor, reopen, and exercise the deepest required header read.
- Complete handover at the exact V2 boundary and execute `X + 1` at 50 ms spacing with its oldest eligible ancestor.

Test execution is **unverified** because Cargo could not create a target directory on the read-only filesystem.

## Round 2 responses

No High; the one Medium is answered with evidence and left to the owner, so no further round.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | A `test-utils` build can write a shallow version-3 directory that a feature-free build opens | **True in principle; not reachable by any binary.** `Kept::for_tests` exists only in unit tests and under `test-utils`. The only `test-utils` builds that write real directories are `kestrel-execution`'s own `handover_memory_tests` (temporary directories) and the sim's `million` measurement (a scratch directory); every other user runs the deterministic runtime's in-memory storage. CI's `release_has_no_test_utils` keeps the feature out of the node's and the CLI's release builds. So a release node meets such a directory only if an operator points it at a test's scratch data. | **No change; for the owner.** The fix Codex suggests, a G4 check of the floor compiled only into feature-free builds, adds a rule no test build can exercise. The owner's design (2026-12-13) puts the boundary at the release guard. | None. |
| 2 | Low | Two stale references | **Yes.** | The configuration ID's definition names format version 3, and Y5 calls `retention(b, X.height, Kept::V2)`. | None. |

**Missing tests:** a shallow version-3 directory opened by a feature-free build (see #1); an interrupted V2-window prune and a handover at the exact boundary (as in round 1: more than 12,000 blocks, and PR 8's state sync).

