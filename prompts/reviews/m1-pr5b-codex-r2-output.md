**Verdict: approve with fixes.** K1 follows steps 1–6, returns `Missing` on an empty provisioning handle, and sets `voting` only when returning `Vote`. K3 cannot write before authorization, after either retirement path, after `new_key`, or after a failed sync. It skips equal and older epochs and syncs forward updates twice. Pinned Commonware confirms the missing-partition behavior and the alternating Metadata copies.

`Observe` is gone from code, tests, README, and PR 6 requirement 9. STATUS matches the 43 signer tests, all of which passed using the existing PR 5b binary. Fresh build and Clippy are **unverified**.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | [PR 5 plan](/home/nate/kestrel-wt/pr5b/docs/superpowers/plans/2026-12-13-m1-pr5-signer.md:23) | D-5 numbering drift | Lines 23, 88 and 198 call the journal check step 6. Line 94 calls `OtherChain` step 4. Line 176 says 1–7. Lines 42 and 44 still describe the deleted branch as a live option. | Use steps 5, 3 and 1–6 respectively, and update the D-2 rationale for D-5. |
| Low | [vote.rs](/home/nate/kestrel-wt/pr5b/crates/signer/src/vote.rs:21) | Failed-write retries report `Corrupt` | `sync` leaves `meta = None`, so `has_key()` fails before `stage_vote` can return the documented `Closed` error. | Check for `Closed` before checking authorization. |
| Low | [Signer spec](/home/nate/kestrel-wt/pr5b/docs/spec/signer.md:286) | K3’s unit test list is incomplete | The K1 decision names match. K3 omits `record_vote_needs_a_voting_key` and explicitly schedules its sim test for PR 6. | List the omitted unit test. |
| Low | [vote_tests.rs](/home/nate/kestrel-wt/pr5b/crates/signer/src/vote_tests.rs:178) | The transition test can catch BINDING regressions but uses an empty blob as its journal fixture | `voting()` only calls `open`, which makes the blob visible to `scan`. | Append and sync a real Commonware journal entry before the stop cases. |

**Missing tests**

- Verify that `record_vote` refuses the same handle after K1 returns `Retired`, and after replacing an authorized key until K1 authorizes the replacement.
- Inject a Metadata sync failure and verify that a later `record_vote` returns `Closed` without changing either copy.