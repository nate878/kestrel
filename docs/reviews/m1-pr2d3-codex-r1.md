You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 1 (tests and measurement: a simulation harness change, sim crate only).

**What this change is meant to do** (M1 PR 2d3; plan `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md`, section "PR 2d3"; decision 0037, F6):
- **The builder** (`sim/src/coded/exec.rs`, `Oracle`): maps any `PayBlock`, finalized or not, to a deterministic Kestrel executed block, roots from its own store, which certifies each block it builds and commits the finalized chain.
- **Members certify through their stores** (`sim/src/coded/certify.rs`): `PayApp::verify`, and `propose` for the leader's own block, call `Store::certify_executed` with the blocks above the member's committed tip. Marshal's ancestry stream is read only down to a block the store holds, as a node reads it.
- **The charge** (owner pre-approved, sim-only, no production code path): `charge` counts the blocks a certification will execute through the store's public API alone (`propose` on a held block is `Ok`), and the member sleeps 33 ms of simulated time per block, holding its store. The store's work runs in its own task, so consensus dropping a timed-out verification cannot lose the store.
- **The scenario** `m1_stall_recover`: finalize votes dropped (the coded vote tap's `drop_finalizes`), a member killed and restarted inside the stall, recovery after the lift.

**Review** `git diff origin/m1/pr2d2-recent...HEAD`. Only `sim/` and docs change.

## Check

1. **Faithfulness.** Does the harness certify what a node would, at the times a node would? Can `charge` miscount (a committed block that is not the tip, a block held only as an ancestor, a refused certification)? Is a dropped verification really harmless to the store slot?
2. **The builder.** Is every block deterministic across members, so a certified block commits from the cache on delivery? Is the foreign-branch path (`recertify` returning false) correct, and can the builder panic on a reachable input in this sim?
3. **The scenario's claims.** Do its assertions prove what the PR says: finalization resumes after the lift, every member reaches the reference's headers, no refusal but `ForeignBranch`? Are the reported numbers what they are labelled (the rebuild depths from the stores' metrics; resident memory, which here is dominated by the harness)?
4. **No production path.** Confirm nothing outside `sim/` changed in code.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
