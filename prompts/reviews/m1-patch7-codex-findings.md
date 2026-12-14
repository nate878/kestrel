# Codex findings: consensus Patch 7 (#87)

Budget: safety code, 3 rounds.

## Round 1: approve with fixes (`m1-patch7-codex-r1.md`, output `m1-patch7-codex-r1-output.md`)

| # | Severity | Finding | Verified | Answer |
| --- | --- | --- | --- | --- |
| 1 | Medium | Eviction can erase a re-proposal rejection: after its gate is dropped, the fallback certifies a non-boundary block re-proposed at a later round from its embedded round. | Yes, the fallback behaves so (`is_inferred_reproposal_at_certify` is false off a boundary). | **Answered, no code.** This is upstream's restart path, unchanged: after any unclean restart the same fallback runs. It needs a notarization at the later round. Honest verifiers refuse to notarize a non-boundary re-proposal: the re-proposal branch sends `Ready(false)` and `false` to Simplex. So with less than one-third Byzantine, that notarization cannot form; Codex found no path to a finalize vote either. A new round check would add a rule to CW's restart path (process rule 2). |
| 2 | Low | The cancellation guarantee was stated more broadly than it holds: started stores and fetches go on, and a staged proposal still waits for its ack. | Yes. | Reworded: E1, decision 0044, the `MAX_GATES` comment, the patch header and the upstream offer. |
| 3 | Low | Claim-time samples understate what the cap can evict. | Yes. | Measured with the cap in place, counting evictions and claims that find their gate evicted. At 16: none in any scenario. At 4: 5 evictions in the 5-minute stall, none of a gate later claimed. Decision 0044 and the patch header carry both. |

**Missing tests:**
- **Added:** `test_coding_gate_cap_round_still_certifies`, an evicted round certifies true. It shares a setup helper with the cancellation test, and both fail without the cap.
- **Answered:**
  - An invalid re-proposal after eviction (finding 1).
  - The leader's staged gate: the staged block and ack are untouched, and `claim` persists a staged proposal even when its gate is gone (`gates.rs`, `claim`).
  - A certification in progress: `claim` removes its gate before driving it, so nothing remains in the registry to evict.

The offered PR is regenerated. Commonware main renamed `SigningScheme` to `Verifier` and `scheme_provider` to `verifier_provider`; its marshal suite passes (639 tests).
