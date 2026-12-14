You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 3 of 3 (the last). This is safety code.

**History:** rounds 1 and 2 found routing Highs in a scheduling slot in front of the store (`prompts/reviews/m1-pr6b-codex-r1-output.md`, `-r2-output.md`). The owner chose to delete the scheduling (decision 0042, which now records the premise instead). Everything is listed in `prompts/reviews/m1-pr6b-codex-findings.md`:
- The store writer is 6a's reviewed first-in-first-out writer again (`crates/node/src/store.rs`; `git diff m1/pr6a-store-task -- crates/node/src/store.rs` should show only `holds`).
- **The premise** (decision 0042): one maximum-size block executes well under the 50 ms block spacing. 6e's `m1_stall_recover` will assert certification latency under the 1.5 s timeout.
- **Round 2's Mediums are fixed:** the ancestry walk plans again when the tip moves or marshal's stream ends, and `verify` rechecks the pause, the gap and BV2 before either verdict.

**Do not reopen the decision to have no scheduling** (decision 0042), unless the premise is false or a hard rule breaks.

**Review** `git diff m1/pr6a-store-task...HEAD` (the whole application PR), focusing on `git diff 6fd43d5..HEAD`.

## Check

1. **The application against CW's `Application` and `Reporter` contracts.**
   - Can `verify` answer false for a block that is not permanently invalid, or true for one the store did not certify?
   - Can `propose` return a block its own store did not certify?
   - Are both cancellation-safe?
   - Is delivery acknowledged only after commit?
2. **The walk (`App::certify`, `next_or_moved`).**
   - Does it terminate, or stay pending only when it should?
   - Can it livelock, spinning the store or the clock?
   - Does it read past a held ancestor?
   - Is racing `Ancestry::next` against a timer cancel-safe for CW's marshal ancestry stream (`marshal/ancestry.rs`)?
   - Is it correct when the committed block moves onto a sibling, onto the candidate, or while a store call runs?
3. **The rechecks:** are AP4, AP5 and BV2 enforced at answer time for both verdicts, without a livelock?
4. **`Store::holds` and `StoreTask::holds`:** are they correct and read-only? Do they change store behaviour?
5. **The premise and its proof plan.** Is decision 0042's argument sound against the pinned CW: what waits on the store, and when? Is the planned `m1_stall_recover` assertion enough to catch the premise failing?
6. **Tests.** Could each fail? Look in particular at `tip_moves_during_ancestry_fetch`, `verify_rechecks_before_answering` and `ancestry_read_only_as_deep_as_needed`, and at the runtime's new simulated timeout. What is missing?
7. **Docs:** AP3, decision 0042, the O5 draft, STATUS and both READMEs against the code.

## Rules

- Verify against the repository files and the pinned sources. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 450 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
