You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: the node's store task (certification, delivery) and the block type consensus carries.

**What this change is meant to do** (M1 PR 6a; plan `docs/superpowers/plans/2026-12-14-m1-pr6-node.md`, PR 6a; execution spec AP3; carried requirement 2 in `docs/superpowers/plans/2026-12-13-m1-pr6-node.md`; decision 0041):
- **`node::block::Block`:** CW's block traits over a Kestrel block's exact bytes.
  - Its digest is the block digest (protocol P4), and its codec is CW's length-prefixed bytes up to `BLOCK_MAX`.
  - It refuses bytes that do not decode, and a context that is not canonical.
  - Genesis's context is derived from the committee's first member.
- **`node::store::StoreTask`:** one long-lived task owns every store write, in arrival order, through a bounded queue.
  - A dropped caller never cancels the work.
  - A store error stops the task, leaves the shared slot empty, and makes every later call `Fatal`.
  - The sim's `Charge` hook exists under `test-utils` only.
- **`kestrel-execution`'s real-chain fixtures** move unchanged into `store::testing_chain` (`test-utils`).
- **Docs:** decision 0041, signer K3's text and network D2's descriptor check. The code for K3's sender wrapper and the descriptor check comes in 6c; review only the text here.

**Review** `git diff origin/main...HEAD`.

## Check

1. **The block type.**
   - Does its digest always equal the store's and the certificates' digest for the same bytes?
   - Is the codec bounded before allocation?
   - Can a block that CW's marshal or shards would carry differ from what the store certifies: other bytes under the same digest, or a context that differs from the one the header's `context_digest` names?
   - Is genesis's derived context exactly `kestrel_consensus::genesis`'s?
   - Does `BoundedBlock::max_encode_size` bound every block `read_cfg` admits?
2. **The store task.**
   - Requirement 2: can any path cancel store work mid-request, or leave the store taken out of the slot by something cancellable?
   - Does `Verdict` map the store's answers exactly: `MissingAncestry` to `Missing`, every other refusal to `Refused`, errors to `Fatal`?
   - On a store error: does the slot stay empty, do pending and later callers get `Fatal` rather than hanging, and does the handle resolve?
   - Are readers safe beside it, as the proofs service expects (`proofs::Shared`)?
   - Is the queue bounded, with nothing unbounded from network input?
3. **`test-utils`:** is the charge hook absent without the feature? Does its count match the sim's (`sim/src/coded/certify.rs`)? Does moving the fixtures change any test, or make CW's consensus crate a non-test dependency of `kestrel-execution`?
4. **Docs.** Do decision 0041, K3's text and D2's line match the approved plan, with the owner's notes: the transparent wrapper, and macOS capped at `OPEN_MAX`?
5. **Tests.** Could each new test fail? What is missing?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (decision 0041) unless they break a hard rule.

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
