You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: the node's application, which proposes, verifies and delivers blocks for CW's coded marshal and Simplex.

**What this change is meant to do** (M1 PR 6b; plan `docs/superpowers/plans/2026-12-14-m1-pr6-node.md`, Tasks 3–4; carried requirements in `docs/superpowers/plans/2026-12-13-m1-pr6-node.md`; execution spec AP1–AP7, BP1, BV2; decisions 0041 and 0042):
- **`node::app::App`:** CW's coded `Application` and marshal's `Reporter`. Every store call goes through 6a's store writer (`node::store::StoreTask`, already reviewed in #85).
  - `propose`: waits for BP1's time, then builds from the pool. It returns only a block its own store certified (requirement 3). On `Missing`, it executes the parent's path, then builds again.
  - `verify`: pending outside BV2's window; true once certified; false only when refused, and otherwise pending. CW's coded marshal has already checked the context, the parent link and the height.
  - The ancestry is read only after `Missing`, and down to the height named (AP5; requirement 1).
  - Both wait while AP4's pause holds, or while the committed block is more than 64 below marshal's finalized tip.
  - **Delivery:** `deliver`, then marshal's acknowledgement, then admission's `committed` (AP3, T5).
- **`node::gate::Gate`** (AP7; decision 0042): one store slot for `verify` and `propose`, handed to the newest waiting view first. A verification at or below the finalized view never takes it. This answers 6a's round-3 High (`prompts/reviews/m1-pr6a-codex-findings.md`): CW keeps dropped verifications alive until finalization. The owner requires that current-view verification never waits behind stale verifications.
- **`node::clock::Pause`:** AP4's watcher.
- **Docs:** decision 0042, the AP7 text, F6's O5 in STATUS, `docs/research/cw-dropped-verification-issue.md`, and the README.

**Review** `git diff m1/pr6a-store-task...HEAD` (6a is #85, already reviewed).

## Check

1. **The application against CW's `Application` and `Reporter` contracts** (`vendor/commonware-consensus/src/lib.rs:437-540`, `marshal/mod.rs:256-275`, `marshal/coding/marshaled.rs`). Look at cancellation safety, what false means, and the acknowledgement ordering.
   - Can `verify` answer false for a block that is not permanently invalid, or true for one the store did not certify?
   - Can `propose` return a block its store did not certify?
2. **AP5's ancestry walk.**
   - Does it terminate? Is it bounded? Is it correct when the committed block moves during the walk (the same branch, a sibling, the candidate itself)?
   - Does it read past what the store needs?
3. **The gate.**
   - Is it cancel-safe? Can the slot leak, or be held across an ancestry read or a clock wait?
   - Can a current-view verification still wait behind stale ones, for example through `propose`'s second `acquire`, or deliveries on the store lock?
   - Is dropping views at or below the finalized view safe against what Simplex and marshal still certify (`simplex/actors/voter/actor.rs:1285-1303`, `marshal/application/gates.rs:194-203`)?
   - Is the waiting map bounded?
4. **The delivery task.**
   - Is the unbounded channel bounded by marshal's `max_pending_acks` in fact?
   - What happens on a store error, and on a gap?
   - Can admission's `committed` deadlock against the store lock?
5. **BV2 and AP4:** the window's arithmetic and overflow, the pause's semantics, and the watcher's use of the runtime's clock.
6. **Tests.** Could each fail? Does `current_view_never_waits_behind_stale` measure what decision 0042 claims? What is missing?
7. **Docs:** do the README, AP7, decision 0042, O5 and the issue draft match the code and the pinned CW?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0041, 0042) unless they break a hard rule.

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
