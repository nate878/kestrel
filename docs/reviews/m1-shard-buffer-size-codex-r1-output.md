## 1. Verdict — Approve with fixes

The production change correctly reduces the per-peer buffer from 64 to 16. No hard-rule regression found. Two small documentation and test gaps remain.

## 2. Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | `docs/decisions/0059-unclaimed-shard-buffer.md:40`, `crates/node/src/engine.rs:82` | Eviction is described as necessarily causing a whole-block fetch. | Consensus B2 permits reconstruction from any sufficient set of valid shards. Losing one can leave enough. Pinned Commonware `marshal/coding/marshaled.rs:360,394,542` distinguishes local reconstruction from explicit fetch fallback. | Say eviction **may** require a fetch or delay certification. Describe two seconds as an estimate, not a guaranteed threshold. |
| Low | `crates/node/src/engine_tests.rs:57–63` | The new test pins the arithmetic but cannot detect the engine reverting to 64 while the constant remains 16. | The test reads `UNCLAIMED_SHARDS` directly. Production independently assigns `peer_buffer_size` at `engine.rs:328`. Commonware's regression test uses its own configuration. | Test the actual configuration supplied to the shard engine, if accessible without introducing unnecessary abstraction. |

### Safety and failure paths

- **Network bounds:** Verified against pinned Commonware `marshal/coding/shards/engine.rs:1075–1094`. Only tracked primary peers receive buffers. A full buffer removes its front entry before insertion. Removed peers lose their buffers.
- **Eviction order:** The wording “usually the oldest” is correct. Commonware uses `swap_remove_back` when claiming buffered shards (`engine.rs:1112`).
- **Memory:** All six payload-bound figures in decision 0059 are correct. The 18-peer bound falls from 604,233,216 to 151,058,304 bytes. Network C2 explicitly covers transport mailboxes separately.
- **Consensus:** B1's assigned-shard verification and B3's durable certification gate remain unchanged. Eviction can affect progress, but introduces no route around either gate.
- **Other hard rules:** No changes to quorum, signing, journal writes, execution, corruption handling, signature formats or transport authentication.
- **Crash and portability:** No new writes, recovery branches, platform-specific operations or timeout settings. The calculated bounds fit even a 32-bit `usize`.

## 3. Missing tests

- Exercise the production configuration with 17 distinct unclaimed shards from one peer and verify that only 16 remain, without disturbing another peer's buffer.
- Force eviction of a subsequently needed shard and verify B1/B3 remain enforced through recovery or timeout. Decision 0059 reports zero such losses in every measured run.

Pinned Commonware's existing `issue_5223_regression_peer_buffer_bound` (`engine.rs:7502`) already covers generic capacity enforcement with oversized-volume input.

**Unverified:** The temporary simulation probe, reported memory measurements, failing-first test history, Linux/Windows runtime results, and current test and Clippy results. This was a read-only source review.

## 4. Anything to simplify

- Keep the single `NonZeroUsize` constant and Commonware's existing eviction mechanism.
- Consider making `UNCLAIMED_SHARDS` private unless another module needs it. The child test module can access a private constant.
- No new byte limiter, retry policy or vendored patch is warranted by this diff.