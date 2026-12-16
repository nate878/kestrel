You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`; consensus vendored in `vendor/commonware-consensus`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** diff, round 1 of 3 (safety code: the wallet's trust and storage). M1 PR 9c-1, plan `docs/superpowers/plans/2026-12-15-m1-pr9-wallet-cli-and-devnet.md` Task 10; decision 0054 (D-4 and the owner's rulings). Spec `docs/spec/wallet-trust.md`: E1, E2, E4, W1–W3, X1, X1a–X1e, B2, P1.

**Review** `git diff origin/m1/pr9b2-devnet...HEAD -- crates`.

## Check
1. **E4 (`anchor.rs`):** can any input make `accept` return a higher anchor without a quorum's valid finalization of exactly that header in epoch 0 on the pinned chain? Is the order (shape, lower, same, evidence, alarm, time, terminal) faithful to E4, and is "an alarm only after verified evidence" a sound reading of E4 step 2 and C5? Does `Pins::new` check every genesis-header field the body fixes?
2. **`verify_finalization`:** is the decode bounded before allocation (B1), and is the fixed rng sound given V5's verifier?
3. **W2/W3 (`store.rs`):** is the Metadata sync the only commit point? Can a crash at any step leave state that opens as something never committed, or show an uncommitted object? Does a failed sync leave the in-memory store consistent? Are index and chain-state decoders exact? Is any path from disk input able to panic?
4. **X1d:** on another chain, is the reset committed before `open` returns, and can an old chain's anchor, balance or object ever be shown for the new chain?
5. **B2/P1 (`budget.rs`):** are the limits right and checked before the work they bound?
6. **Tests:** does each named spec test prove its rule (would it fail with the rule removed)?

## Rules
- Verify against the code, the spec and pinned Commonware. Mark anything you cannot verify as "unverified".
- Do not reopen decision 0054's approved choices.

## Output
Keep it under about 500 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | file:line | issue | evidence | smallest fix.
