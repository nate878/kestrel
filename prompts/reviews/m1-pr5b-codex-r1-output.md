**Verdict: approve with fixes.** K1 follows steps 1–7 in order, checks the chain even for `voted = 0`, and awaits both K5 syncs before returning `Retired`. `Reason` matches the M2 message, and `Debug` redacts the key. All 35 signer tests passed using the existing PR 5b binary. A fresh build and Clippy are unverified.

The partition name matches the spec. Pinned Commonware opens existing sections at init and creates the first blob on the first artifact append, which can be a certificate. Pruning removes sections strictly below `last_finalized − view_retention` with saturation, so it preserves the synced finalization section (`voter/actor.rs:285,672,1190,1452`, `simplex/mod.rs:845`, `segmented/manager.rs:287,340,479`). A healthy restart before K3’s first sync sees the old BINDING, and after either sync it can see the new BINDING with the journal already present. K1 accepts both, including at a new epoch. The documented F1 and AR4 gaps remain.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [vote.rs:20](/home/nate/kestrel-wt/pr5b/crates/signer/src/vote.rs:20) | K3 can write before K1 authorizes voting. | KEY and BINDING alone pass the guard. A freshly opened record can advance BINDING without `start`, potentially triggering false retirement on restart. | Require a successful `Startup::Vote` for the current key and clear that authorization on retirement or replacement. |
| Medium | [PR 6 requirement 10](/home/nate/kestrel-wt/pr5b/docs/superpowers/plans/2026-12-13-m1-pr6-node.md:25) | Reporter delivery can leave BINDING stale beyond AR4’s write window. | The voter sends the durable vote to the batcher and broadcasts it independently. Batcher overflow can discard `Constructed` before reporting it (`batcher/ingress.rs:133–145`). | Require a non-droppable first-own-vote notification from the voter after journal sync, with the metadata write off the voting path. |
| Medium | `CLAUDE.md` disk-input rule | Pinned Metadata can panic on a disk-derived version. | A checksum-valid `u64::MAX` panics at open. `MAX−1` reaches K3’s first sync and panics there (`metadata/storage.rs:126,383`). | Track with 5a and have Commonware return a typed error for version exhaustion. |
| Low | Signer spec test lists and PR 5b plan | Coverage and write documentation drift. | K1 omits `interrupted_retirement_resumes_on_start` and `start_with_journal_present`. Task 4 still says one sync. README, STATUS, and PR 6 requirements 9, 11 and 12 otherwise match the intended behavior. | Update the test list and Task 4 to match D-4. |

**Missing tests**

- K1: wrong chain plus a missing same-epoch journal must return `OtherChain`. An unvoted key must start at a nonzero epoch without a journal.
- K3: crash before, between, and after both syncs at an epoch transition. Assert the exact reopened BINDING and successful startup with a real synced journal.
- K3: reject calls before `start` and after retirement. Assert an older-epoch call leaves both blobs byte-identical.
- PR 6: force batcher overflow on the first durable own vote and verify BINDING still advances.