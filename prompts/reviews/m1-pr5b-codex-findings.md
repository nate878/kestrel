# M1 PR 5b: Codex findings

## Round 1 (approve with fixes; `m1-pr5b-codex-r1.md`, output `m1-pr5b-codex-r1-output.md`)

Confirmed by Codex against CW: the voter creates a section's first blob on its first append, and pruning keeps the synced finalization's section, so a voted epoch's partition is never left empty by CW.

| # | Severity | Finding | Verified | Action |
| --- | --- | --- | --- | --- |
| 1 | Medium | K3 could write BINDING before K1 authorized the key (open, then `record_vote`), or after a retirement. | Yes. | Fixed: `Record` tracks the key K1 authorized (`voting`), which a retirement or a new key clears. Test `record_vote_needs_start_to_authorize`, red first. |
| 2 | Medium | The reporter can miss the first own vote: CW's batcher drops `Constructed` on overflow (`batcher/ingress.rs:133-145`), so BINDING can stay older beyond AR4's one-write window. | Yes (CW source). | **Owner** (PR 6 design): recorded as an open item under PR 6 requirement 10. |
| 3 | Medium | CW `Metadata` panics on a checksum-valid version at `u64::MAX` (`storage.rs:126`, `383`). | Yes; the same as 5a's round 1 #3. | No change: a panic stops the node, and it needs damage that passes CRC32. Upstream. |
| 4 | Low | Test lists drift; the plan's Task 4 says one sync. | Yes. | Fixed: K1's and K3's test lists, and the plan's Task 4 (D-4). |
| — | Tests | Another chain with a missing journal; an unvoted key at a later epoch; K3 stops at an epoch transition; an older-epoch call leaves the blobs byte for byte. | — | Added: `other_chain_comes_before_missing_journal`, `unvoted_key_starts_at_a_later_epoch_without_journal`, `binding_at_epoch_transition_survives_each_stop`, `older_epoch_vote_leaves_both_copies_unchanged`. The batcher-overflow test is PR 6's. |

Medium 1's fix changes behaviour, so a round 2 ran after the owner's decision on 5a.

## Round 2 (approve with fixes, Lows only; `m1-pr5b-codex-r2.md`, output `m1-pr5b-codex-r2-output.md`)

Codex confirms: K1 follows steps 1–6, an empty handle is `Missing`, `voting` is set only when `Vote` is returned, and K3 cannot write before authorization, after either retirement path, after `new_key`, or after a failed sync. `Observe` is gone.

| # | Severity | Finding | Action |
| --- | --- | --- | --- |
| 1 | Low | The PR 5 plan's step numbers and the D-2 text predate D-5. | Fixed (steps 5, 3 and 1–6; D-2 notes it is superseded in part by D-5). |
| 2 | Low | After a failed write, `record_vote` reports `Corrupt`, not `Closed`. | Fixed: it checks the handle first. |
| 3 | Low | K3's test list omits `record_vote_needs_a_voting_key`. | Fixed. |
| 4 | Low | The transition test's journal is an empty blob, not a real CW journal entry. | No change: K1 step 5 checks only that the partition holds a blob (the spec's rule). A real journal is PR 6's sim (`binding_written_after_first_vote`). |
| — | Tests | Refused after `Retired` and after `new_key` until K1 runs again; a `Closed` handle after an injected sync failure. | Added `record_vote_refused_after_retired_or_replaced`. Sync-failure injection is left to the sim's storage faults (PR 6). |

No High and no behaviour-changing Medium, so no round 3 (owner's rule).
