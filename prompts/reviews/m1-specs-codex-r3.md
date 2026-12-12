# Codex review: M1's specs (spec mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at v2026.11.0, `2a4fd93`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** spec.

**What this change is meant to do:** draft the specs and the pull-request plan for milestone M1. M1 puts every component on one PC under Commonware's deterministic simulation, and ends with one local-devnet script that runs real node processes on loopback with test keys only. The owner approved the goal with these guardrails:
- no batches spec (M6);
- lean specs, one or two lines per rule plus its proving test;
- a network spec covering only what M1 needs, with S3 (the handshake) parked.

**Review:** `git diff main...m1/specs` on branch `m1/specs`. This is round 3: rounds 1 and 2 and their responses are in `prompts/reviews/m1-specs-codex-findings.md`. Check that each fix holds, and look for anything the fixes broke. The new pages are:
- `docs/spec/protocol.md`
- `docs/spec/execution.md`
- `docs/spec/network.md`
- `docs/decisions/0033-m1-scope.md`, which holds the scope and the nine-PR plan.

Check them against the existing specs they must agree with:
- `docs/spec/wallet-trust.md`: HeaderV1, the committee record, the provisional receipt, H5, L, B1;
- `docs/spec/storage.md`: Q1, Q2, G1–G5, Limits, O-S4;
- `docs/spec/crypto.md`: contexts and roles, I1, addresses, composite sizes;
- `docs/spec/signer.md`: K0–K6, the rotate-consensus-key transaction;
- `docs/spec/consensus.md`: V8, O-C6, the application interface;
- `docs/design/kestrel-testnet-plan.md`: Accounts and transactions, Staking and economics, Networking, Resource admission, Build plan.

Verify against the pinned Commonware source under `~/.cargo/registry/src/*/commonware-*-2026.11.0` and `vendor/commonware-consensus`.

## Check

1. **Correctness and completeness.** Is every rule precise, testable, and named with its proving test? Are the byte layouts exact and self-consistent? Recompute the transfer size (2,662), `MAX_TXS` (393), the key record (1,379) and the fee example. Does anything contradict an existing spec or the design? Is anything M1 needs missing? For example:
   - the application's propose, verify and certify against `Store`;
   - how `verify` learns the round's leader for BV1;
   - genesis creation;
   - restart.
2. **Safety.** Does anything weaken a hard rule? Pay most attention to:
   - determinism: BV2's clock use, and V2's ancestor window;
   - finalizing only executed, stored blocks (BV3 with G1);
   - signature and ID formats (P3, V4, V5);
   - bounds on network input (T2–T4, C1, C2, P2);
   - corruption handling.
3. **Replay and spending.** Can a transaction be included twice, outlive its window, or be spent by anyone but the key holder? Look at V2–V5 and E1. Is supply conserved apart from burned fees (E3, E4)?
4. **Failure paths.** Check a crash between execution and commit, malformed input, and a full pool or backlog.
5. **The plan.** Does decision 0033's split give pull requests of one concern each, each building and passing on its own? Is anything ordered wrongly?
6. **O-N1.** Is the stated conflict real, given consensus V8 and the transport hard rule? Are the options complete?
7. **Simplicity.** Is anything more than M1 needs, or not lean enough?

## Rules

- Verify against the files and the pinned Commonware source. Do not guess, and mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1, and do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 1,000 words.
1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | spec and rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
