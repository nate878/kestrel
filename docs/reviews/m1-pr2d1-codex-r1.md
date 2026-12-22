You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3 (safety code: block validity, certification and finalized delivery).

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

## Check

1. **Binding and identity** (`store/input.rs`, `store/commit.rs` `certify_input`, `ancestors`, `deliver_input`).
   - Can any block, an ancestor included, be found by digest (committed, cached or as ancestry) before its body is bound?
   - Is genesis's exemption from the `context_digest` check sound? Its header's `context_digest` is zero by protocol P5.
   - Can a different body ever certify or commit under a held digest?
2. **BV1 completeness** (`ledger/validity.rs`, `consensus/src/context.rs`, `consensus/src/leader.rs`).
   - Is every BV1 item checked, on every path that executes a block: certification, ancestry replay, delivery without a cached state?
   - Does `Schedule` name the leader CW's Simplex elects at the pin? Check the participants' order and the elector's input.
   - Is the payout the genesis payout of that member?
3. **BV3 and corruption.**
   - Does every refusal of a finalized block in `deliver` become `Error::Corrupt` before anything is written?
   - Is the ledger's error mapping right (`ledger_error`)?
   - Is the committed parent's header always in the archive when needed, including after a handover and a prune?
4. **Determinism (D1).** Is execution free of clocks, floats and hash-map order on these paths? Does `execution_is_deterministic` prove it?
5. **The test path.** Can any production code reach `Input::Executed` or the `*_executed` forms without `test-utils`?
6. **Memory.** The cache now keeps each block's executed form. Check what the PR claims about the extra held memory.
7. **Tests, spec and docs.**
   - Do the new and rewritten tests prove the claims? Start with `real_tests.rs`, `validity_tests.rs`, `tests/leader.rs` and `tests/context.rs`.
   - Are the rewritten executed-form tests (`cache_tests.rs`, `catchup_tests.rs`, `tests.rs`) still meaningful?
   - Compare storage G1 and G5, the execution and consensus READMEs, and STATUS with the code.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
