You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: the validator's consensus engine wiring.

**What this change is meant to do** (M1 PR 6d; plan `docs/superpowers/plans/2026-12-14-m1-pr6-node.md`, Task 6; network C1, C2, PS1; consensus O-C6; execution AP6; signer K3; storage G5; decisions 0041, 0043, 0045 and the new 0047):
- **`node::engine::engine`:** CW's coded marshal (immutable finalized archives), p2p resolver, shard engine, `Marshaled` around `App`, and Simplex, as the sim's coded node (`sim/src/coded/node.rs`) wired them. Kestrel adds:
  - `OwnVotes` on the vote sender and `OwnReported` on the reporter, raising `Running`'s cell (K3);
  - the voter's partition `kestrel_signer::journal_partition(chain_id, 0)`;
  - AP6: Simplex's floor is `start::floor(marshal's newest archived finalization, running.synced)`, else genesis's commitment. Marshal starts from `running.synced` while present, else from genesis: marshal's own height-0 block if archived, else the store's retained genesis header;
  - O-C6's pinned elector; epoch 0 under `FixedEpocher` with L = 2⁶³; `ForwardPolicy::Disabled`; `max_pending_acks` = 4;
  - marshal's archive sections sized for F4 (decision 0047);
  - a key outside the genesis committee is refused.
- **`node::channels`:** the eight ids, `quota` (the table's rate at burst 1), `Limits::compute` (CW's helpers at n = 127, pinned), and `Framed`, which drops frames over a channel's limit before decoding (C1).
- **The sim:** takes the node's `Elector`, `pinned_elector` and `Timeouts`; `engine_config_is_pinned` moves to the node.
- **The plan:** 6e and 6g requirements added.

**Review** `git diff origin/main...HEAD`.

## Check

1. **The wiring against the template and CW's harness** (`marshal/mocks/harness.rs`): is anything missing, reordered or misconfigured? Is the reporter chain right: `OwnReported` around `Marshaled`, and nothing else needed? Does any task escape the engine's task, and does aborting the handle stop everything?
2. **AP6 and marshal's start.** Look at `Start::Floor` with a synced finalization below marshal's processed height after a restart, and at `Floor::Finalized` from marshal's own archive with a voter journal present. Is "marshal's height-0 block, else the store's retained header" always the anchor `ensure_genesis_anchor` accepts (`marshal/core/actor.rs`)?
3. **K3.** Is `OwnVotes` on the only sender the voter uses for its own votes, and `OwnReported` on the reporter the voter's replay reaches?
4. **C1 and C2.** Is each limit the largest frame CW sends on that channel at n = 127? Check `simplex/limits.rs`, `marshal/limits.rs` and the coding variant. Does `Framed` keep the inner receiver's capacity semantics? Is C2's arithmetic right?
5. **Decision 0047.**
   - Are the archive sizes safe? A section size is fixed for an archive's life.
   - Does a 256-view cache section change marshal's pruning or durability guarantees (consensus D1, decision 0034)?
   - Is the burst-1 concern real (`p2p utils/limited.rs`)?
6. **Errors:** is every disk or network path free of `unwrap`, `expect` and `panic!`, with corruption stopping the node?
7. **Tests:** could each fail? What is missing that 6e will not cover?
8. **Docs:** do the README, decision 0047, STATUS and the plan match the code?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040, 0041, 0043, 0045, 0046) unless they break a hard rule.

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
