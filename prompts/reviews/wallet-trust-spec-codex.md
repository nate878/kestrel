# Codex review template

Copy everything under the line, fill in the brackets, and attach the files listed.

---

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** spec

**What this change is meant to do:** Define wallet trust. It covers the three owner keys and their revocation, checkpoints and the trust window, the terminal epoch header and catch-up, the wallet's three promises, state and receipt proofs (with a new `history_root` MMR in the header), retention, sizes at 7 and 20 validators, and the S4 tests. All formats are fixed now; the wallet build is staged across M2–M5 (decision 0015). Check especially: the long-range argument behind the 154 h window (C3, open question 1); the handoff checks E2–E3; the trust-update sequence ranges (A3–A4); the bounds (B1); and every Commonware citation against `2a4fd93`.

**Attached:**
- `CLAUDE.md`
- the spec pages this touches: `docs/spec/wallet-trust.md` (new); decisions `docs/decisions/0011`–`0015` (new); `docs/spec/signer.md` (context layout it reuses, D4 conflict table); `docs/spec/consensus.md`; `docs/design/kestrel-testnet-plan.md` sections Addresses and the wallet, Storage, Security model (Trust anchors) and Validators (Coordinated restart)
- spec mode: the full spec draft
- diff mode: the diff, from `git diff main...HEAD`

## Check

1. **Correctness against the spec.** In diff mode, does the code do exactly what the spec says, no more and no less? In spec mode, is every rule precise, testable and complete?
2. **Safety.** Does anything weaken a hard rule in `CLAUDE.md`? Pay most attention to:
   - signing durability;
   - quorum;
   - finalizing only executed and stored blocks;
   - signature formats;
   - determinism;
   - corruption handling;
   - bounds on network input.
3. **Failure paths.** Check crash at each write, malformed input, timeouts, resource exhaustion, and differences between Linux and Windows.
4. **Tests.** Does every safety rule touched have a failing-first test, vector or model case? Is anything untested that should be?
5. **Simplicity.** Is anything more complex than it needs to be, or duplicated, or abstracted without two real uses?

## Rules

- Verify against the attached files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1.
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
