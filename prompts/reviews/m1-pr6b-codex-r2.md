You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`; tokio in `~/.cargo/registry/src/*/tokio-1.54.1`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3. This is safety code.

**Round 1** rejected with two Highs on the store slot (`prompts/reviews/m1-pr6b-codex-r1-output.md`). The owner approved a redesign, recorded with every fix in `prompts/reviews/m1-pr6b-codex-findings.md`:
- The slot (newest view first) now lives in 6a's store writer (`crates/node/src/store.rs`, `gate.rs`). `certify` and `build` carry their view.
- The permit moves into the spawned store task and is freed only when the work ends. It is rechecked against the finalized view under the lock, at the start.
- Deliveries and pruning stay in arrival order.
- A cancelled waiter removes its own entry.
- `App`'s gate calls are deleted.
- **Medium fixes:** rechecks before answering, and an ancestry walk that stops at held ancestors (the new `Store::holds`).
- **Low:** the O5 draft and decision 0042's wording.

**The owner's rule for this round:** if you find another High in request routing (how requests reach the store), say so plainly. The owner will then decide whether the scheduling is needed at all.

**Review** `git diff m1/pr6a-store-task...HEAD`, focusing on `git diff 9313a7a..HEAD`.

## Check

1. **The slot.**
   - Can a current-view certification or build still wait behind a stale one beyond the one store call already running? Consider cancellation at each await in `StoreTask::ask`, the finalized recheck, deliveries on the lock, and `propose`'s second `build`.
   - Can the slot leak, or be freed early?
   - Is `Waiting`'s `Drop` sound against a concurrent handover? Can it deadlock on the gate's mutex?
   - Is the waiting map bounded by live requests?
2. **`Stale`.** Is answering nothing (verify pending) at or below the finalized view safe against what Simplex and marshal still need (`simplex/actors/voter/actor.rs:1285-1303`, `marshal/application/gates.rs:159-203`)?
3. **The walk.**
   - Does it terminate, and read no more than needed?
   - Is it correct when the committed block moves, onto a sibling or onto the candidate, or when a held ancestor is evicted between `holds` and `certify`?
   - Can `holds` under the read lock stall behind writers in a way that matters?
4. **The rechecks.** Are AP4, AP5 and BV2 now enforced at answer time without a livelock?
5. **`Store::holds`:** is it correct and read-only? Does it change store behaviour?
6. **Tests.** Could each new test fail? Look at `slot_held_until_detached_work_ends`, `finalized_view_rechecked_at_start`, `cancelled_waiters_leave_no_entry`, `verify_rechecks_before_answering` and `holds_committed_and_cached`. What is missing?
7. **Docs:** AP7, decision 0042, the O5 draft, STATUS and both READMEs.

## Rules

- Verify against the repository files and the pinned sources. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0041, 0042) unless they break a hard rule.

## Output

Keep it under about 450 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
