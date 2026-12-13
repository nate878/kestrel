You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of 3 (safety code: block validity, certification and finalized delivery).

**What this change is meant to do** (M1 PR 2d1; plan `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md`, PR 2d, decisions D-3 and D-4):
- **Block validity.** BV1 (`docs/spec/execution.md`) in `ledger::validity`:
  - `bind`: the body items, `tx_root` and, above genesis, `context_digest`;
  - `check`: the header and context items against the parent's header.
  - The context check is `kestrel_consensus::context::check`, and the leader comes from `kestrel_consensus::leader::Schedule`, the pinned `RoundRobin` (O-C6) over the participants ordered as the consensus scheme orders them.
- **Real certification and delivery.** `Store::certify(chain, bytes, ancestry)` and `Store::deliver(chain, bytes)`:
  - decode a real block, and bind it before any lookup by digest;
  - run BV1 against the parent's header (the cached block's, or the committed one's from the archive);
  - execute it with the ledger (V), then stage it and check its roots (G1).
  - A finalized block that fails is corruption (BV3).
- **Test forms.** The executed-block forms (`certify_executed`, `deliver_executed`, `create_executed`) are now behind `test-utils` and trust their blocks as given (D-3). The stand-in body hash `body_root` is deleted.
- **Cache entries.** Each cached block now keeps its executed form, for its WAL entry and for its child's validity.
- **Out of scope:** V2 (`recent`) is the next PR (2d2, by plan D-5's walk).

**Review** `git diff origin/m1/o2-certified-path...HEAD`. The base branch is reviewed separately; ignore its changes.

Round 1 rejected it. Its findings and the responses are in `prompts/reviews/m1-pr2d1-codex-findings.md`, and the fixes are in commit 8f090ad (`git show 8f090ad`).

## Check

1. **Each round 1 fix.** Is each fix complete and correct?
   - **High:** `Chain` is immutable. `bind(chain, block)` checks the chain ID before any lookup. `check` refuses a parent of another chain. Can any cached or committed result still be reused, or any block executed, under rules other than the store's chain's?
   - **Genesis:** an empty context at height 0. Is any other body under the genesis digest still accepted?
   - **Gap:** `Block::read_header` agrees with `Block::decode` on everything it reads. Delivery refuses a gap before reading the body.
   - **Replay:** ancestors are bytes until they execute. Is every ancestor bound before its body is used, and is nothing looked up by an unbound block's own digest?
2. **New problems.** Did the fixes add any, for example:
   - double decoding that changes a verdict;
   - a refusal now reported in a different order;
   - lifetimes or borrowed bytes that could outlive the caller's data?
3. **Anything round 1 did not cover**, across the same scope as round 1's checklist.
4. **Tests and docs.** Do `real_refusal_tests.rs`, `header_read_alone` and the updated `block_validity` prove the fixes? Compare storage G1, the protocol and execution READMEs, and STATUS with the code.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
