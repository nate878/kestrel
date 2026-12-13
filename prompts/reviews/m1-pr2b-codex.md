You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff (round 1 of at most 3; safety code).

**What this change is meant to do:** M1 PR 2b in `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md`, stacked on 2a (`m1/pr2a-records`).
- `kestrel-execution`'s `ledger::execute` runs a block's transfers in order. It works on a `BTreeMap` overlay of the parent's state, through a `View` over the parent's staged batch or the applied state.
- V1 and V3–V6 make the block invalid. E1–E5 and F1 give the block's final changes and its receipts. The tips are credited once to the payout, and the tip receipt comes last.
- `State::get_at` reads through a staged batch with CW's `MerkleizedBatch::get`.
- `kestrel_protocol::receipts::Fields` encodes the receipt.
- V2 and block validity are 2d's.

**Review** `git diff origin/m1/pr2a-records...HEAD`. Read:
- `docs/spec/execution.md` (Definitions, State and formats, Receipt, A1, A2, V, E, F);
- `docs/spec/wallet-trust.md` (Receipt, H5);
- the plan's Global Constraints, Review Focus and PR 2b section.

## Check

1. **Correctness against the spec.**
   - Every V rule, in order, on the running state.
   - Every effect and the cost formula, including when sender, recipient and payout coincide.
   - The creation fee once per new account in a block.
   - Keys supplied twice.
   - The receipt bytes and the tip receipt.
   - Is anything accepted that should be refused, or refused that the spec allows?
2. **Determinism and safety.**
   - Any unchecked arithmetic, panic path, or unbounded allocation reachable from a transaction or stored state?
   - Is corruption ever treated as missing data, or a storage error as an invalid block (or the reverse)?
   - Does `get_at` read the right state through a chain of staged batches (pinned CW source)?
3. **Tests.** Does each named test prove its rule, with the spec's exact cases? Is any case in the plan's Review Focus 1–3 missing?
4. **Simplicity.** Is anything more complex than it needs to be?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
