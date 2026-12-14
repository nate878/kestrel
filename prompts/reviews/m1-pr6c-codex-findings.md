# M1 PR 6c: Codex findings

## Round 1 (reject; `m1-pr6c-codex-r1.md`, output `m1-pr6c-codex-r1-output.md`)

**Stopped for the owner:** two findings need a spec decision (D2's wording; K3 and AR4).

| # | Severity | Finding | Verified | Disposition |
| --- | --- | --- | --- | --- |
| 1 | High | A refused start can change storage: G4's recovery, and CW's `Metadata::init` repairing one damaged copy, run before the wrong-genesis and missing-record refusals. | Partly. These are recovery steps that a start with the right configuration also runs, and none of them turns a refusal into a later acceptance: no ID, no record and another chain stay refused. But the README and STATUS claimed "a refused start creates nothing", and a voter with no record ran G4 first. | **Fixed:** a voter's `Record::open` (it lists both copies before CW opens them) now runs before `Store::open`. K1, which can retire the key, still runs only after the chain check, so a wrong genesis never retires it. Test: `start_never_creates` (a voter with neither its record nor its stores is refused for the record, and no partition exists). The README and STATUS claims are corrected. **For the owner:** D2 says start "never creates or removes anything", while G4 itself removes an uncommitted block. Proposed wording: "It provisions nothing: it creates no store and no record. G4's recovery is the only repair it makes." A read-only preflight before G4 would be a new mechanism for no safety gain. |
| 2 | Medium | Raising the cell takes `watch`'s write lock, which competes with the record task's read. | Yes. Both sides hold it only to compare or copy one `u64`; no I/O or await happens under it (`own_votes.rs` `raise`, `start.rs` `record_votes`). | Answered with this evidence. The coalescing (the record writes the highest epoch) is now documented. |
| 3 | Medium | Replay can leave BINDING stale. CW's voter skips replayed artifacts at or below its replay floor before reporting them (`simplex/actors/voter/actor.rs:1166-1168`). So a node that voted, crashed before K3's first write, and restarts with a floor at or above those votes reports none of them. | Yes. AR4's "the replay report writes BINDING at the next start" does not hold for votes at or below the floor. The node's next own vote of the epoch writes BINDING. The gap: if another stop and a lost journal come before that vote, K1 sees `voted = 0` and starts. Its floor then comes from marshal's archive, which can be below the lost journal's finalization, so it could vote again in views it voted in before. | **For the owner** (a signer spec change, K3 and AR4). Options: (a) at start, a non-empty journal for (c, e) with BINDING older than e writes BINDING = (c, 1, e) before the engine starts. That is conservative: it may claim a vote the node never sent, which can only retire a key, never start one. (b) A CW patch that reports own votes before the floor filter. (c) Accept it as part of AR4's window and document it. Recommended: (a). It is one rule in K3, needs no patch, and closes the gap. |
| 4 | Low | On macOS, an inherited soft limit above `OPEN_MAX` stays above it. | Yes. | Answered: a soft limit the process already holds is valid. `raise_nofile` only raises, and lowering one would be a new behaviour with no user. |

Missing tests named by Codex, deferred: injected record-sync and prune errors resolving `stopped()` (no fault hook exists in `Record` yet; 6g adds the record's crash points); a raise during a pending record sync; votes with the production `Commit` and a start after a handover (6e/6f, with the real engine).

### Owner decisions (2026-12-14) and the fixes
- **Finding 1 (D2):** the wording is approved: "It provisions nothing: it creates no store and no record. G4's recovery is the only repair it makes." It is now in network D2, and decision 0045 is approved.
- **Finding 3 (K3/AR4):** option (a), as decision 0046: K1 step 6 writes BINDING = (c, 1, e) with both syncs when the epoch's journal holds a blob and BINDING is older. The signer spec now has K1 step 6, K3's crash sentence, AR4 (it ends at the next start), O1's closed path and the changelog.
  - **Tests, failing first:** `journal_with_older_binding_records_the_vote_at_start`, and `crash_stop_and_lost_journal_never_restart_the_key` (without the rule, the third start returns `Vote`).
  - The test helper `vote_tests::voting` now writes the journal after K1, as the voter does, unless K1 step 5 requires it first.

## Round 2 (approve with fixes; `m1-pr6c-codex-r2.md`, output `m1-pr6c-codex-r2-output.md`)

| # | Severity | Finding | Verified | Disposition |
| --- | --- | --- | --- | --- |
| 1 | Medium | `Record::start` set `voting` before step 6's journal listing, so a failed listing left the handle authorized. | Yes. | **Fixed:** the listing runs first. Test: `failed_journal_listing_leaves_the_key_unauthorized` (a scan fault injected by the runtime; `record_vote` is then refused). It failed first. |
| 2 | Low | Q1's check passed a partition that exists but holds neither copy, and CW's `init` then created both. | Yes. | **Fixed:** a partition without CW's `left` or `right` copy is refused as `ConfigIdMissing` before `init`. One copy left is still CW's to recover. Test: `open_leaves_a_partition_without_either_copy_unchanged`. It failed first. |
| 3 | Low | The replacement case in `record_vote_refused_after_retired_or_replaced` no longer proved K3's write, since step 6 wrote BINDING first. | Yes. | **Fixed:** it now starts in a fresh epoch with no journal, asserts BINDING is unvoted, then records the vote. |
| 4 | Low | O1 and Writes did not list K1 step 6 as a BINDING writer. | Yes. | **Fixed** in the signer spec (Writes; Security argument, Loss detection). |

Missing tests named by Codex, deferred:
- A real synced own vote replayed below the floor, then a stop and a lost journal: needs the engine (6g's `binding_written_after_first_vote` family).
- Step 6's write interrupted at each sync: covered by the existing `binding_at_epoch_transition_survives_each_stop`. After 0 syncs its restart now runs step 6, since the journal for epoch 2 exists.

## Round 3 (approve; `m1-pr6c-codex-r3.md`, output `m1-pr6c-codex-r3-output.md`)

| # | Severity | Finding | Verified | Disposition |
| --- | --- | --- | --- | --- |
| 1 | Low | `check_id`'s comment overstated the no-creation guarantee: with one copy left and a mismatched ID, CW's `init` can recreate the other copy before the mismatch is returned. | Yes. | **Fixed:** the comment is scoped to the neither-copy refusal and names the one-copy case. |

The round budget (3) is spent; the PR is ready for the owner. Missing tests named by Codex, deferred: each Q1 copy removed in turn (CW's recovery, existing behaviour); a fault at each step-6 sync, a real vote replayed below the floor, and record-write or prune failures resolving `Running::stopped()`, which need 6g's record crash points and the engine.
