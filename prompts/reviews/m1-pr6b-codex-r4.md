You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`; tokio in `~/.cargo/registry/src/*/tokio-1.54.1`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 4, the final round the owner allowed. This is safety code. The owner treats any High as a stop.

**History:** round 3 rejected (`prompts/reviews/m1-pr6b-codex-r3-output.md`). The owner's decisions and every fix are in `prompts/reviews/m1-pr6b-codex-findings.md`, under "Owner decisions on round 3".
- **The leader executes once.** `build` hands its fill's executed form to certification (`Store::certify_built`, `Input::Built`, `crates/execution/src/store/{build,input}.rs`). Every other certification check still runs. Decision 0038's D-3 is amended.
- **The premise is restated** (decision 0042): the writer's full work per view stays under 50% of the loaded view time. It is measured by `sim/src/measure/writer.rs` (a hand-run measurement).
- **The ancestry walk** waits on the writer's change signal (`StoreTask::changes`), never a timer, and plans again on any store change.
- **The proof plan** in 6e counts certifications that miss their view's deadline.
- **New tests:** the wrong context, the sibling commit, the same-height cache fill, and `build_executes_once`.

**Settled; do not reopen:** no scheduling in front of the store (decision 0042), and the leader's single execution, as the owner specified it.

**Review** `git diff origin/main...HEAD`, focusing on `git diff 0da20f4..HEAD`.

## Check

1. **The single execution.**
   - Does `certify_built` run every check `certify` runs, except the ledger's run: binding, BV1 against the parent, V2 through `check_recent`, the bounds, staging and every root?
   - Is the fill's executed form exactly what `execute::execute` would produce for the block's transactions (`ledger/execute.rs`: `push` on `Err` changes nothing; `finish`)?
   - Can the leader propose a block its own store, or any other honest store, would refuse?
   - Is the counter (`executions`) still right?
2. **The change signal.**
   - Is any wakeup lost between the walk's look at the store and its wait?
   - Is the signal sent after every request, the fatal path included, and after the lock is released?
   - Can the walk livelock, or spin, under constant changes?
   - Is a stopped store handled?
3. **The walk:** it must terminate or stay pending only when it should; read no more than needed; and handle the sibling, the candidate and a same-height fill.
4. **The measurement.** Does `writer_work_per_block` measure what decision 0042 says: a full block's build, a certification by another store, and a delivery with its syncs? Is the busy-share arithmetic right? Are the table's labels honest?
5. **Docs:** AP1, AP3, decisions 0038 and 0042, the O5 draft, STATUS, the 6e plan step and both READMEs.
6. **Tests.** Could each new one fail? What is missing?

## Rules

- Verify against the repository files and the pinned sources. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 450 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
