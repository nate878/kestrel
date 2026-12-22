You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: execution, and the leader's block.

**What this change is meant to do** (M1 PR 3b; plan `docs/superpowers/plans/2026-12-13-m1-pr3-recent-index-and-building.md`, PR 3b; execution spec BP2, V, BV1; decision 0038, D-3):
- `ledger::execute::Execution` (`new`, `push`, `finish`) runs a block one transaction at a time.
  - `push` changes nothing on `Err`.
  - The tip-sum overflow is checked before the transfer's own checks. This is a deliberate precedence change: a transaction that both overflows the tip sum and fails V now reports `Overflow`; the block's verdict and the index are unchanged.
  - `execute` is rebuilt on it.
- `ledger::order::Order` gives BP2's order: the sender head with the highest tip per byte first, ties to the earliest arrival, with each sender's queue by (nonce, arrival).
- `Store::build(chain, parent, context, timestamp_ms, pool)`:
  - finds a held parent (committed or cached), otherwise `MissingAncestry`;
  - runs BV1's header and context checks on a header skeleton;
  - takes the V2 window from the same walk as `check_recent`;
  - runs `Order`, skipping V2 misses and `push` refusals, and stopping at `MAX_TXS` or at the first transaction that would pass `BLOCK_MAX`;
  - takes the roots from `propose`;
  - then certifies the bytes with `certify`, and returns them only if that passes.
- `Chain::epoch` is shared by BV1 and the builder.
- BP1's clock wait and BP3 (F6's empty-block rule) are PR 3c's, not this PR's.

**Review** `git diff m1/pr3a-recent-index...HEAD`. PR 3a (#73) is the base and is under separate review.

## Check

1. **Determinism and validity.** Is every block `build` returns valid under BV1 and V, and certified by the same code a verifier runs? Is `build` deterministic for the same store, inputs and pool, with no hash-map iteration, no floats and no clock?
2. **The refactor.** Does `execute` give exactly the old verdicts (the deleted code), except for the documented precedence? Does `push` truly leave the overlay unchanged on every `Err`?
3. **BP2's order.** Is `Head`'s `Ord` a total order consistent with `Eq`? Is any overflow possible in the `u128` products? Is each transaction offered once? Are a sender's nonces kept in turn?
4. **Bounds and input.** The pool comes from the network (PR 4). Is anything unbounded in its size? Is there a `panic` or an index that can fail? Is the size accounting exactly protocol P1's encoding?
5. **Tests.** Do `builds_valid_blocks`, `builder_stops_at_block_limits`, `builder_needs_a_held_parent`, `order_by_tip_per_byte` and `order_keeps_nonces_consecutive` prove BP2? Do the spec, the README and STATUS match the code?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
