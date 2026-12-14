You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`; tokio in `~/.cargo/registry/src/*/tokio-1.54.1`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 3 of 3 (the last). This is safety code.

**History:** rounds 1 and 2 found Highs in the store task's queue (`prompts/reviews/m1-pr6a-codex-r1-output.md`, `-r2-output.md`). Under process rule 3 the owner approved a redesign, recorded in `prompts/reviews/m1-pr6a-codex-findings.md`:
- There is no channel and no worker. A request awaits the store slot's owned write lock (tokio's `RwLock`, FIFO), then, with no await in between, spawns its work under the handle's long-lived context (the node's root context, `context.child("store_request")`), never the caller's. CW aborts a task's children when the task ends.
- A store error leaves the slot empty and fires a one-shot stop signal. Later requests are `Fatal` at once.
- Round 2's Mediums are fixed: genesis's body is checked in `Block::new`, and the sim's charge uses the store's own execution count (`Store::executions`).

**Review** `git diff origin/main...HEAD`, focusing on `git diff 56b946a..HEAD`. If that commit does not exist, use the last commit, "6a redesign (owner)…".

## Check

1. **Requirement 2: can store work be cancelled?**
   - Is there any await, or any path, between taking the guard and spawning?
   - Is the spawned task ever a descendant of the caller's task under CW's supervision rules (`commonware-runtime src/lib.rs:380-415`), given that the handle holds `Arc<E>` made by `ctx.child("store")` in the node's root task?
   - Can a dropped `answer` or a panic leave the slot empty without the stop signal?
2. **Fatal paths:**
   - Does every waiting or later caller get `Fatal` and never hang?
   - Does the stop signal fire exactly once?
   - Can a reader see a half-written store?
3. **Order and bounds:**
   - Are writes served in arrival order?
   - Is anything unbounded from network input? There is now no queue cap: in-flight requests are bounded by their callers (CW verifications and proposals, marshal's `max_pending_acks`). Is that true?
4. **Genesis:** does `Block::new` refuse every genesis body protocol forbids, and still accept the genesis marshal archives and reads back (`marshal/core/actor.rs:297-337`)?
5. **`Store::executions`:**
   - Is it counted exactly once per ledger run, in `input.rs` and `build.rs`?
   - Is it absent from release builds?
   - Does it change any store behaviour?
6. **Tests:** could each new test fail? Look at `worker_outlives_an_aborted_request`, `store_error_stops_the_store`, `genesis_body_is_protocols` and `charge_counts_executed_blocks`.
7. **Docs:** do the README, decision 0041's D-2, STATUS and the findings file match the code?

## Rules

- Verify against the repository files and the pinned sources. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen the owner's redesign unless it breaks a hard rule.

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
