# Codex review template

Copy everything under the line, fill in the brackets, and attach the files listed.

---

You are reviewing one change to Kestrel 3. Kestrel 3 is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** spec

**What this change is meant to do:** Define the signer: what Kestrel relies on in Commonware's vote journal, deterministic vote signing, the signer record and key retirement, rotation through the offline authority key, halt detection and coordinated restart. It closes risk O1 as far as a home validator can and lists what it cannot close as accepted risks AR1–AR6.

**Attached:**
- `CLAUDE.md`
- the spec pages this touches: `docs/spec/signer.md` (new), `docs/spec/consensus.md` (carried requirements, upstream issue draft), decisions `docs/decisions/0002`–`0007`, and the edited design lines (signing roles, slashing table, Crash safety and Security model invariant 1)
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

**Focus for this spec:**
- Check every `CW path:line` citation against Commonware `2a4fd93`, especially J1–J4, X1–X3 and the journal repair behaviour behind AR2.
- Check that K1's order and K3's write timing cannot retire a key after an ordinary crash, including whole-committee power loss and a crash at an epoch boundary.
- Check that D1 (deterministic ML-DSA) is permitted by RFC 10073 §3.2 and §10.2 and FIPS 204 §3.4, and that D4 closes the encoding-malleability framing case.
- Check that R1–R3 fence a retired key for good, that C1–C8 cannot let an old-chain signature count on the new chain, and that a carried-over key (K1 step 2) cannot be used to double-sign across the restart.
- Check that the A2 flush checks are implementable on Linux and Windows as written.
- The owner has settled the following; challenge them only if one breaks a hard rule: no proposer signature (0002), no storage patch (0004), no machine-ID binding and the M3 gap (0005), no proof of possession (0006), keys carry over at a restart (0007).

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
