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

