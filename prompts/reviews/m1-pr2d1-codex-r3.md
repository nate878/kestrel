You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 3 of 3, the last (safety code: block validity, certification and finalized delivery).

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

Round 1 rejected it; round 2 approved it with fixes. The findings and responses are in `prompts/reviews/m1-pr2d1-codex-findings.md`. Round 1's fixes are commit 8f090ad; round 2's are commit 525c87e (`git show 525c87e`). Round 2's verbatim output was not saved, so this round also rechecks the whole diff.

## Check

1. **Round 2's fix.** `Chain::of` now takes the genesis body's bytes and decodes them (P5), and takes the members' keys from `genesis::members`, which `admit` shares. Does every member now have exactly one payout, and can any path build a `Chain` whose rules differ from the bytes its chain ID hashes? Is `BlockReject::Payout` truly unreachable for a decoded genesis?
2. **Round 1's fixes**, briefly: `Chain` immutable and bound before any lookup; an empty context at height 0; the gap refused before the body is read; ancestors bound one at a time before their bodies are used.
3. **Anything earlier rounds did not cover** in the diff: BV1's items against `docs/spec/execution.md`, BV3 in `deliver`, G1 in `certify`, and the `test-utils` forms (D-3) never reachable from a release build.
4. **Tests and docs.** Does `chain_of_decodes_genesis_bytes` prove the fix? Compare storage G1, the execution README and STATUS with the code.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
