You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3. This is safety code: the node's store task and the block type consensus carries.

**Round 1** rejected with two Highs and a Medium (`prompts/reviews/m1-pr6a-codex-r1-output.md`; dispositions in `prompts/reviews/m1-pr6a-codex-findings.md`):
- **The body is now bound:** execution's `bind` is split into the chain check and `bind_body` (`tx_root` and the context), which `Block::new` also runs.
- **The store queue is bounded:** it uses CW's re-exported `mpsc` (tokio's), and a caller reserves its place before it builds its request.
- **The sim's charge** skips work the store refused early, and delivery gaps.
- **New tests.**

**What the whole change does:** M1 PR 6a, as in round 1's prompt (`prompts/reviews/m1-pr6a-codex-r1.md`).

**Review** `git diff origin/main...HEAD`, focusing on `git diff 9e7dbd9..HEAD` (round 1's fixes). If that commit is not found, use the commits after "Codex round 1 prompt for 6a".

## Check

1. **The binding.**
   - Does `Block::new` now refuse every body its header does not bind, through every decode path CW uses: `read_cfg`, and genesis?
   - Does `bind` behave exactly as before for the store, error for error and in the same order?
   - Is any binding check now done twice in a way that could disagree?
2. **The queue.**
   - With tokio's bounded `mpsc` and `reserve`, can the queue exceed `QUEUE`?
   - Can a cancelled caller leave a request without a place?
   - Do `queue_never_exceeds_its_bound` and `queued_callers_see_the_stop` prove that, and could they fail?
   - Is `oneshot` (now tokio's) dropped correctly when the task stops?
3. **The charge:** does it match the sim's old counts for each outcome?
4. **Anything new:** panics, unbounded growth, cancellation hazards, doc drift (the README, decision 0041).

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (decision 0041) unless they break a hard rule.

## Output

Keep it under about 400 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
