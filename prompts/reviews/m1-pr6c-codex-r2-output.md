**Verdict: Approve with fixes.** K1 step 6 closes decision 0046’s sequence once the intermediate start succeeds. Steps 1–5 still take precedence, and `stage_vote` cannot move BINDING backward.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [start.rs:90](/home/nate/kestrel-wt/pr6c/crates/signer/src/start.rs:90) | A failed journal scan leaves the record authorized. | `self.voting` is set before `holds_blob().await?`. A scan error returns without a key but leaves the handle able to accept `record_vote`. Node startup drops that handle. | Complete the scan before setting `self.voting`. |
| Low | [config.rs:304](/home/nate/kestrel-wt/pr6c/crates/execution/src/state/config.rs:304) | Q1 still creates metadata on a refused open. | An existing empty partition passes `Ok(_)`. Commonware `Metadata::init` opens and creates both copies before the missing ID is detected. | Refuse when neither expected copy exists. Preserve Q1’s single-copy recovery. |
| Low | [vote_tests.rs:230](/home/nate/kestrel-wt/pr6c/crates/signer/src/vote_tests.rs:230) | The replacement test no longer proves that K3 records a vote after authorization. | The helper leaves an epoch-0 blob, so the replacement’s start writes BINDING before the final `record_vote(0)`. The other helper callers preserve their intended starting states. | Start the replacement in a fresh epoch and assert BINDING is unvoted before calling `record_vote`. |
| Low | [signer.md:387](/home/nate/kestrel-wt/pr6c/docs/spec/signer.md:387) | O1 still says BINDING advances only after durable votes. | Step 6 deliberately accepts a section containing only certificates or an empty section left before append. | Update O1 and the BINDING writer list to include K1 step 6. |

R1 finding 1’s ordering fix holds. A missing voter record stops before G4, and wrong genesis stops before K1. Commonware’s existing signer-copy normalization under 0040/F1 can still run outside G4. Finding 2’s lock-scope evidence holds, though “never blocks” overstates it. Tokio `watch` takes a write lock, and the record task drops its read guard before I/O. Finding 4’s raise-only behavior matches the disposition.

For finding 3, pinned Commonware opens existing sections at init and creates new sections on append before sync. Blob presence is therefore the conservative predicate 0046 intended. Either sync error aborts startup. On reopen, an older BINDING retries step 6 if the journal survives. If the first sync landed, K1 can see the new BINDING while the other copy remains stale. Later damage to the newer copy remains F1.

**Missing tests** · Execution **unverified** in this read-only review.

- Replay a real synced own vote below the floor, then stop, lose the journal, and verify retirement. The current test uses an empty blob named `b"0"`, which Commonware cannot replay as a section.
- Interrupt each step-6 sync and inspect both copies after reopen.
- Start with an existing empty Q1 partition and verify it stays empty.