You are reviewing a spec change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** spec, round 2 of 2. M1 PR 9c-1: the wallet's chain on the local devnet. Decision 0054 D-4 (approved with a guard: the path exists only in builds with the CLI's `devnet` feature; CI `release_has_no_devnet`; every devnet output labelled `DEVNET`, `--json` included) and D-7 (wallets on one PC share client key 1; two wallet commands at once on one devnet are refused). Plan: `docs/superpowers/plans/2026-12-15-m1-pr9-wallet-cli-and-devnet.md`, 9c-1 to 9c-3. Context: `docs/spec/network.md` D1 (the devnet files), `crates/cli/src/devnet.rs`, `crates/node/src/config.rs`.

**Review** `git diff origin/m1/pr9b2-devnet...HEAD -- docs/spec`. Round 1 (`prompts/reviews/m1-pr9c1-codex-spec-r1-output.md`) and its rulings (`prompts/reviews/m1-pr9c1-codex-findings.md`) are fixed in it: check each fix first, then the checks below.

## Check
1. **X1a's pins:** does the devnet give the wallet everything "What the binary pins" requires for the M2 rules 9c builds (E1, E2, E4 under epoch 0's committee, S1, H1–H3, W1–W3, X1, B1–B2, P1–P3)? Is anything the wallet needs missing from the devnet's files (D1), or does X1a take something from a source the wallet should not trust? Is "no R, B or C, so A3–A6 and C1–C6 have nothing to verify" true, or does any M2 rule still read the network state (W1 key 1, A5)?
2. **The trust boundary:** is the assumption line enough? Can a devnet build's path be reached in a build without the feature, or can a release binary be made to read `~/.kestrel/devnet`? Is `release_has_no_devnet` (modelled on `release_has_no_test_utils` in `.github/workflows/`) a sufficient proof?
3. **X1b and X1c, the reset:** is it consistent with X1 (new chain state, old saved proofs "previous chain")? Can a wallet show an old devnet's receipt, balance or anchor as the new chain's, for example if `~/.kestrel/devnet` changes during a command, or a devnet is re-initialised at the same path?
4. **X1d:** is the label rule testable as written? Is the one-command-at-a-time rule stated where it belongs, and is it enough (two wallets under different `HOME`s, one devnet)? Does Commonware's storage hold (`runtime/src/storage/hold.rs`) already cover any of it?
5. **Lean spec:** each rule 1–2 lines plus its test. Anything redundant, or anything belonging in a decision instead?

## Rules
- Verify against the repository and the pinned Commonware source. Mark anything you cannot verify as "unverified".
- Do not reopen decision 0054's approved choices.

## Output
Keep it under about 400 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | spec:line | issue | evidence | smallest fix.
