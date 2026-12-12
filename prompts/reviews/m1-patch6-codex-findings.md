# Codex findings: consensus Patch 6 (PR #52)

Each round verbatim, then the responses.

## Round 1 (commit 149c7c3), verbatim

**Verdict — approve with fixes.** Both skipped writes now report `Aborted`, but certification recovery can still return success without storing the block.

| Severity | File and line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [gates.rs](/home/nate/kestrel-wt/review/vendor/commonware-consensus/src/marshal/application/gates.rs:323), [marshaled.rs](/home/nate/kestrel-wt/review/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:597), [actor.rs](/home/nate/kestrel-wt/review/vendor/commonware-consensus/src/marshal/core/actor.rs:733) | Recovery can bypass D1 and B3. | Both the coded verify join and the proposer drop the gate sender on failed durability. `drive` treats that as a recovery request. Recovery can find the block in the in-memory buffer, validate it, and get `true` from `Mailbox::certified` even when the notarized write also skips. Local lookup precedes the resolver’s floor check. | Require the recovery write to confirm storage or an existing durable copy before certification returns success. Preserve recovery for genuinely dropped gates. |
| Medium | [cache.rs](/home/nate/kestrel-wt/review/vendor/commonware-consensus/src/marshal/core/cache.rs:414) | The new post-write lookup adds a disk-reachable panic. | At the pin, `has_at` checks the exact view and full digest by reading the index journal. It faithfully detects presence, but the read can fail and the new branch panics, contrary to `CLAUDE.md`. | Use the archive’s write-acceptance result or effective section floor to detect a skipped put without a second read. |
| Low | [durability.rs](/home/nate/kestrel-wt/review/vendor/commonware-consensus/src/marshal/core/durability.rs:39) | An ordinary prune skip is logged as runtime shutdown. | `Durable::durable` maps `Aborted` to `false`. Callers abandon the operation or attempt recovery. They do not shut down the actor. | Make the log and gate comments describe both cases. |

Accepted writes still return the archive’s sync handle, and duplicates still request a sync covering the existing write. I found no live round that needs the skipped write. Marshal prunes behind a previously witnessed, processed finalization. A lagging voter can still attempt certification there, which is why the recovery finding matters.

The regression covers both skip paths and a retained-write control. The cached negative-control binary failed at the below-floor assertion. The recorded patched runs show 560 marshal and 63 simulation passes. Patches 3–6 reproduced all 124 vendored source files from pinned Git. Full published-crate verification is **unverified** because `vendor-check.sh` could not create its temporary directory.

**Missing tests**

- Exercise coded certification after a skipped verify or proposer write while the block remains available only in memory.
- Check a write at the effective section floor and a duplicate submitted while the original sync is still in flight.
## Round 1 responses

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | Certification recovery (`Mailbox::certified`) can still succeed without storing, through `put_notarized` | **Fixed.** Confirmed: `put_notarized` returned a ready `Ok` for a pruned epoch, and the archive ignores a put below its floor. Patch 6 now covers both writes. Its other two callers only await `Durable::durable`, which maps `Aborted` to false without panicking. D1 and issue draft 5 now name both writes. Rules added: none; the same rule covers a second write path. |
| 2 | Medium | The post-write `has_at` read adds a disk-reachable panic | **Fixed by deletion.** The read is gone. The manager records the round it last pruned to (`view_floor`), and a write below it returns `Aborted` without touching the archive. The archive's own floor is the same value: it is set by the same prune, and it also starts at zero after a restart. When the round's epoch had no open cache at the prune, the check is conservative and never reports a stored-nothing write as durable. |
| 3 | Low | The debug line calls a prune skip a runtime shutdown | **Applied.** It names both causes. |

Missing tests: the test now covers both writes, a write at the floor, a write below it, a pruned epoch, and writes before any prune. The in-memory-only certification-recovery path is the `put_notarized` case. A duplicate submitted while its original sync is in flight is unchanged by the patch (the verified archive's `exists` branch), so it is not added.

## Round 2 (commit e7ed450), verbatim

**Verdict — approve with fixes.** Both genuine prune skips now report `Aborted`, closing the round 1 certification-recovery bypass. The new guard also rejects writes the pinned archive would accept.

| Severity | File and line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [cache.rs](/home/nate/kestrel-wt/review/vendor/commonware-consensus/src/marshal/core/cache.rs:732) | `view_floor` is stricter than the archive’s write floor. | With 10 items per section, pruning to view 45 sets the archive floor to 40. Both guards reject views 40–44 before checking for an existing copy or requesting sync. If the epoch has no open cache at prune time, its archive opens later with a zero floor, but the manager still rejects writes below the requested view. [Pinned archive prune](/home/nate/kestrel/target/cw/storage/src/archive/prunable/storage.rs:595) | Record the section-aligned floor only when that epoch’s archives are pruned. Keep the persisted epoch-floor check for older epochs. |
| Low | [durability.rs](/home/nate/kestrel-wt/review/vendor/commonware-consensus/src/marshal/core/durability.rs:23), [gates.rs](/home/nate/kestrel-wt/review/vendor/commonware-consensus/src/marshal/application/gates.rs:264), [issue draft 5](/home/nate/kestrel-wt/review/docs/spec/consensus.md:571) | Documentation still describes shutdown as the only cause of failed durability and equates the requested prune view with the archive floor. | The debug log now names skips, but the API and gate comments still say shutdown only. The issue draft also cites pinned line 490 for the notarized return, which is at line 482. | Update the comments and draft to describe the effective section floor and both causes of failed durability. |

`persist_verified` forwards the handle through `verified_deferred`. `Mailbox::verified` and the proposer gate map `Aborted` to failed durability. The coded verify join withholds a successful verdict, and recovery through `Mailbox::certified` now fails on a skipped notarized write. The other notarized callers continue processing. Accepted writes and retained duplicates still use the archive’s sync handle. Round 1’s added disk read and panic are gone. On restart, both in-memory view floors reset to zero and the persisted epoch floor still applies.

I found no candidate needed for new finality below the floor. Marshal prunes behind a previously witnessed, processed finalization. A lagging voter can still abandon stale certification without shutting down.

The regression covers both write methods, both skip reasons, and successful controls. The cached negative control failed at the below-floor assertion. Recorded runs show 560 marshal and 63 simulation passes. `vendor-check.sh` itself is **unverified** because the filesystem is read-only. An in-memory replay of patches 3–6 against the checksum-verified published crate matched all 130 vendored files, and offline Cargo metadata selected the vendored copy.

**Missing tests**

- Prune to 45 with 10-item sections and check both writes at 39, 40, and 44, including a retained duplicate with sync in flight.
- Prune with no open cache for the target epoch, then check writes before and after restart, including the persisted pruned-epoch rejection.
- Exercise coded certification recovery with a below-floor block available only in memory.
## Round 2 responses

Codex confirms that round 1's bypass is closed and that the added read and panic are gone. No High.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | Medium | `view_floor` is stricter than the archive's section-aligned floor, and conservative for an epoch with no open cache at the prune | **Kept, and documented.** Confirmed: the archive prunes to the section start (`storage/src/archive/prunable/storage.rs:595-637`). The guard uses the round marshal asked to prune to. Marshal needs no view below it, since it prunes behind a processed finalization, so rejecting the rest of that section costs nothing. Matching the archive exactly would add per-epoch state (delete before add). The cache, D1, issue draft 5 and the patch header say so. The test now prunes to 45 and checks 45 (stored), 44 and 39 (not durable). No behaviour changes, so no further round (budget: 2 of 3 used). |
| 2 | Low | `Durable` and `gates::resolve` comments name only shutdown; the draft cites line 490 | **Applied.** Both comments name the skipped write. The draft cites line 482. |

Missing tests: the section case is added. The no-open-cache case is conservative by construction (it rejects, never accepts). The in-memory certification-recovery path is the `put_notarized` case.
