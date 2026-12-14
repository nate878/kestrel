You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 3 of 3 (the last). This is safety code: the validator's consensus engine wiring (M1 PR 6d).

**Rounds 1 and 2** (outputs `prompts/reviews/m1-pr6d-codex-r1-output.md` and `-r2-output.md`; dispositions in `prompts/reviews/m1-pr6d-codex-findings.md`). After round 2 the owner decided four points (decision 0047, and the findings file's last section). Those decisions are settled; do not reopen them.
1. CW's `expect` on disk errors is accepted as "stops the node". The code rule covers Kestrel's own code. Tests prove neither runtime catches task panics.
2. Marshal starts from CW's floor start (`Start::Floor`) at the newer of the synced finalization and marshal's newest finalization at or below the store's committed height. Genesis is its start only on a fresh node (`node::archives::starts`; execution AP6).
3. Marshal's finalized archives are CW's prunable archives (4,096-height sections), pruned every 60 s below the store's b = committed − `RT0_HEIGHTS` (consensus B4; `archives::prune_marshal`).
4. The votes channel's burst is 3 (network C2).

**Review** `git diff origin/main...HEAD`, focusing on `git diff d89373a..HEAD`.

## Check

1. **Point 2 against pinned CW** (`marshal/core/actor.rs`: `init`, `apply_floor`, `install_floor`, `derive_cutoff`; `marshal/core/floor.rs`):
   - Floor at or below marshal's durable processed height: is it a no-op?
   - Floor above it (up to `max_pending_acks` = 4 acknowledgements lost): does delivery resume at the floor block without skipping a block the store has not committed (storage G5)?
   - Is the floor block always local, or could marshal wait on peers for it?
   - Can a finalization at or below the committed height ever be one the store has not committed?
2. **Point 3:**
   - Is the prunable archive a drop-in for marshal's store traits (`marshal/store.rs`)?
   - Does pruning below b ever remove a block marshal still needs: one awaiting delivery, the floor block (point 2) at a later restart, or one a peer's catch-up needs within RT3's hour?
   - Are files and disk bounded?
3. **Point 4:** C2's arithmetic, and `Limits::queued`.
4. **Point 1's tests:** do they prove a panic in the engine's tree ends the runtime?
5. A last pass for a High or a behaviour-changing Medium.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040, 0041, 0043, 0045, 0046, and the owner's points in 0047) unless they break a hard rule.

## Output

Keep it under about 450 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
