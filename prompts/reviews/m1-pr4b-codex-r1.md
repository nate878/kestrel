You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: network input bounds, a signature check, and execution and store APIs. The diff includes the network spec's T2 text, approved by the owner with the plan (#77).

**What this change is meant to do** (M1 PR 4b; plan `docs/superpowers/plans/2026-12-13-m1-pr4-pool.md`, PR 4b; network spec T2, T3; decision 0039, D-1 to D-3):
- **`kestrel_node::pool::Admission`:**
  - **`receive`:** runs T2's items in the spec's order against the published tip, before any signature check: decode, chain ID, the envelope cache, the verified-ID cache, `recent` (a committed block in V2's index that the next block on the tip can still name), the sender's leaf, keys stored or supplied, the nonce range (64), and 64 per sender in the pool and queue. Then T3's caps: 4,096, and 256 per peer. The envelope is cached only once queued.
  - **`verify_next`:** under a `RateLimiter` of 2,000 a second, pops round robin across peers, rechecks T2's state items, then calls `authorize`. A valid transaction enters the verified-ID cache and the pool.
  - **`committed`:** feeds the pool each sender's new nonce and the tip's time.
- **`ledger::execute::authorize`** (V4, V5) is extracted from `apply`, which calls it: one signature check.
- **`View::account`** reads an account's records on a view.
- **`impl From<execute::Error> for store::Error`** replaces `ledger_error`.
- **`Index`** gains a digest → height map, and `Store::committed_recent(digest)` gives a committed block's time.
- `kestrel-node` takes `kestrel-crypto` and `commonware-cryptography` as normal dependencies.

**Review** `git diff m1/pr4a-pool...HEAD`. 4a (#79) is the base, under separate review.

## Check

1. **T2's order and items.**
   - Is every item checked exactly as the spec's revised T2 says, in its order, with no signature check before the queue?
   - Is the envelope cached only when queued?
   - Is the per-sender count right across the pool and the queue?
2. **T3.**
   - Are the caps enforced before growth?
   - Is the round robin fair, so that no peer can starve another?
   - Is the budget one for all peers?
   - Does any path skip the recheck, or verify a transaction twice?
3. **The signature check.**
   - Does `apply` give exactly the old verdicts and errors after `authorize`'s extraction (compare with the base `execute.rs`)?
   - Does admission's use of it match V4 and V5, the supplied-keys case included?
4. **Store and index.**
   - Is `by_digest` always consistent with the links, through push, trim and rebuild at open?
   - Does `committed_recent` answer only committed blocks in the index?
5. **Bounds and failures.**
   - Is anything unbounded in network input?
   - Is any `panic` reachable?
   - Do store errors propagate as corruption, never as a drop?
6. **Tests and docs.** Do the admission tests and `committed_recent_by_digest` prove T2 and T3? Do the spec, the READMEs, STATUS and the carried requirements match?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
