You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: bounds on network input, and an execution API.

**What this change is meant to do** (M1 PR 4a; plan `docs/superpowers/plans/2026-12-13-m1-pr4-pool.md`, PR 4a; network spec T4, T5; decision 0039):
- `ledger::order::Priority` is the one tip-per-byte comparison: highest first, then earliest arrival, compared as `u128` products. BP2's `Order` uses it, and so does the node's pool.
- `Order::new` and `Store::build` take their pool as an iterator in arrival order. Behaviour is unchanged.
- `kestrel_node::pool::Expiring` is a T4 cache: at most `cap` keys, each for `ttl`, the oldest evicted first. A clock that steps back never expires an entry early.
- `kestrel_node::pool::Pool` is T5's pool:
  - **Caps:** at most 10,000 transactions and 64 MiB.
  - **Eviction:** an insert evicts the lowest tip per byte until both caps hold. It is refused, with nothing changed, if the new transaction would itself be evicted. A held ID is never replaced.
  - **Leaving:** `committed(nonces, tip_ms)` removes a sender's transactions below its new nonce, and those whose `recent` is out of the window of a block on the tip (`tip_ms + 50`).
  - **`candidates()`:** the pool in arrival order, for `Store::build`.
- Admission (T2, T3) is PR 4b, not this one.

**Review** `git diff origin/main...HEAD`. The base may also carry the plan PR #77 (docs only).

## Check

1. **Bounds.**
   - Can any input sequence grow `Expiring` or `Pool` past its caps, or leave the indices (`entries`, `by_priority`, `by_arrival`, `by_recent`, `by_sender`, `bytes`) inconsistent?
   - Is eviction atomic: is a refusal truly free of changes?
   - Can anything panic or overflow?
2. **Ordering.**
   - Is `Priority`'s `Ord` total and consistent with `Eq`?
   - Is BP2's order unchanged by the refactor (compare with the base `order.rs`)?
   - Is "lowest, then newest on ties" what `Pool` evicts?
3. **T5's leave rules.**
   - Is "a finalized block includes it, or its sender's nonce passes it" correctly one rule?
   - Is the window test exactly V2's for the next block on the tip?
4. **Time.** Does `Expiring` keep its "never early" guarantee and its cap under any sequence of `now` values?
5. **Tests and docs.** Do `caches_bounded`, `pool_bounds_and_eviction` and `pool_leaves_on_nonce_and_window` prove T4 and T5? Do the READMEs, the network spec's T5 line, decision 0039 and STATUS match?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
