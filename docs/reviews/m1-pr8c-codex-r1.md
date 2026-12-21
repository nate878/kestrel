You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 1 (tests and simulation). M1 PR 8c, state sync in the sim. Plan `docs/superpowers/plans/2026-12-15-m1-pr8-state-sync.md` Tasks 6–7; decision 0053, especially D-5, D-10 and D-11. It is stacked on 8b (`m1/pr8b-sync-start`, #104).

**Review** `git diff origin/m1/pr8b-sync-start...HEAD`.

What it adds:
- **Sim harness:**
  - `ns::Member::lost` and `ns::generation`: a member that lost its stores reads every partition but its signer record and vote journal under a new generation. It then starts with `Begin::Sync`.
  - The B3 probe follows the generation.
  - New `Coded` methods: `start_within`, `start_until`, `adopt`, `start_all_but_these` and `sync`.
- **`m1_state_sync` scenarios:**
  - `young_chain`;
  - `restarts`;
  - `max_reply` (n = 7: frames exactly at the sync limit are refused and their sender blocked; one byte over is dropped);
  - `offer_names_another_block` (a spliced real offer gets its peer blocked, and the start does not halt);
  - `limit` (nightly: the 30-minute stop, then a restart that completes).
- **`m1_flooded_peer`** also floods the sync channel.
- **Storage tests:** `pruned_floor_tests.rs` (D-11).

## Check
1. **Do the scenarios prove what their doc comments and the spec's proved-by lines claim?**
   - Look for assertions that pass vacuously.
   - Look for samplers that cannot see what they bound. Example: `m1_flooded_peer`'s serves-in-flight sampler.
   - Look for timing that makes a case moot. Examples: a sync finishing before the stop it should hit, or fakes never asked.
2. **Is the generation scheme sound?**
   - Can a lost member read any old store or marshal partition?
   - Does any probe or helper still read the old prefix?
3. **`m1_state_sync_limit`:** is the reported finding right? After the limit, the restart fetched the whole new range: Y1.5 keeps only durable journal sections, and a 2¹⁶-operation production section holds the whole sync. Is its assertion the strongest true one?
4. **`pruned_floor_tests.rs`:** do they reach the exact floor, and decision 0034's residual 1?

## Rules
- Verify against the repository and the pinned Commonware source. Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040–0052; 0053's D-1 to D-11).

## Output
Keep it under about 400 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | file:line | issue | evidence | smallest fix.
- Missing tests, one line each.
