# Codex review: consensus spec (spec mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** spec

**What this change is meant to do:** Define the consensus spec for spike S1 part 1: the four Kestrel patches to Commonware Simplex and the simulation suite that tests them. Check especially:
- **W1–W5 and decision 0022:** the claim that under n = 3f + 1 and the cap 3 × top-f weight < W, every count-based threshold Commonware ships (2f + 1 for readiness, assembly and the skip gate; f + 1 for `minimum_shards`) decides exactly as the weight rule Q = ⌊2W/3⌋ + 1 would, so Patch 1 needs no change to Commonware's batcher, skip gate or coded marshal. Look for any count-based site on a Simplex or marshal path that W5's table misses (`grep -rn 'quorum\|max_faults\|participants().len()\|N3f1'` at `2a4fd93`).
- **V5:** that certificate acceptance is weighted for every committee, including ones a wallet accepts that break W1, and that the certificate encoding and bounds (State and formats, V7) match Commonware's `Signers` and vector codecs.
- **L1–L3:** that removing the routine certificate broadcasts (`actors/voter/actor.rs:1013-1039`) and adding the stalled-view fetch on nullify retry restores liveness in every case broadcasts covered (selective Byzantine vote delivery, reconnect, late join), using the resolver's `produce` as shipped (`actors/resolver/state.rs:325-348`, `376-395`).
- **B1–B3:** the reconstruction and finalization argument under weights.
- **The Quint model** (`crates/consensus/quint/weighted_simplex.qnt`, README): whether M2 models Simplex faithfully enough for M3's safety claims, and whether the runs are non-vacuous (M5's recorded results; the `byzFollow` and `catchUp` shortcuts must not add reachable states); and the nightly `quint-model` job in `.github/workflows/nightly.yml`.
- **T1–T16:** whether each scenario can fail if its rule is broken.

**Attached:**
- `CLAUDE.md`, `crates/consensus/CLAUDE.md`
- the spec pages this touches: `docs/spec/consensus.md` (rewritten); `docs/decisions/0022-consensus-spec-choices.md` (new); `crates/consensus/quint/weighted_simplex.qnt` and `README.md` (new); `.github/workflows/nightly.yml` (the `quint-model` jobs); `docs/spec/signer.md` (D4, J1–J4, AR3); `docs/spec/crypto.md` (C1–C4, I1); `docs/spec/wallet-trust.md` (committee record, E2, E3, RT3); `docs/decisions/0002`, `0003`, `0010`; `docs/design/kestrel-testnet-plan.md` sections Consensus, Staking and Build plan
- spec mode: the full spec draft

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
